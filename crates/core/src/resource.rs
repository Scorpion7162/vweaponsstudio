use crate::builder::{text, value};
use crate::{ComponentEntry, Node, WeaponEntry, WeaponPackProject, asset_name};
use anyhow::{Context, Result, bail, ensure};
use globset::{GlobBuilder, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum MetaKind {
    Components,
    Archetypes,
    Animations,
    Personality,
    Weapons,
    WeaponPatch,
}

impl MetaKind {
    const ALL: [Self; 6] = [
        Self::Components,
        Self::Archetypes,
        Self::Animations,
        Self::Personality,
        Self::Weapons,
        Self::WeaponPatch,
    ];

    fn directory(self) -> &'static str {
        self.schema().0.trim_end_matches(".meta")
    }

    fn schema(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Components => (
                "weaponcomponents.meta",
                "WEAPONCOMPONENTSINFO_FILE",
                "CWeaponComponentInfoBlob",
            ),
            Self::Archetypes => (
                "weaponarchetypes.meta",
                "WEAPON_METADATA_FILE",
                "CWeaponModelInfo__InitDataList",
            ),
            Self::Animations => (
                "weaponanimations.meta",
                "WEAPON_ANIMATIONS_FILE",
                "CWeaponAnimationsSets",
            ),
            Self::Personality => (
                "pedpersonality.meta",
                "PED_PERSONALITY_FILE",
                "CPedModelInfo__PersonalityDataList",
            ),
            Self::Weapons => ("weapons.meta", "WEAPONINFO_FILE", "CWeaponInfoBlob"),
            Self::WeaponPatch => (
                "weapons_patch.meta",
                "WEAPONINFO_FILE_PATCH",
                "CWeaponInfoBlob",
            ),
        }
    }
}

fn export_manifest(groups: &[(MetaKind, String)]) -> String {
    let mut manifest = String::from("fx_version 'cerulean'\ngame 'gta5'\n\nfiles {\n");
    for (_, directory) in groups {
        manifest.push_str(&format!("    '{directory}/*.meta',\n"));
    }
    manifest.push_str("}\n\n");
    for (kind, directory) in groups {
        manifest.push_str(&format!(
            "data_file '{}' '{directory}/*.meta'\n",
            kind.schema().1
        ));
    }
    manifest
}

fn metadata_group(groups: &mut Vec<(MetaKind, String)>, kind: MetaKind) -> &str {
    if groups.last().is_none_or(|(last, _)| *last != kind) {
        // Keep separately declared runs in order when an import interleaves metadata types.
        let directory = if groups.iter().any(|(previous, _)| *previous == kind) {
            format!("meta/{}/{:08}", kind.directory(), groups.len())
        } else {
            format!("meta/{}", kind.directory())
        };
        groups.push((kind, directory));
    }
    &groups.last().expect("metadata group just added").1
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MetaFile {
    pub kind: MetaKind,
    pub root: Node,
}

impl MetaFile {
    pub fn detect(xml: &str) -> Result<Self> {
        let root = Node::parse(xml)?;
        let kind = MetaKind::ALL
            .into_iter()
            .find(|kind| kind.schema().2 == root.tag)
            .with_context(|| format!("Unsupported metadata root {}", root.tag))?;
        Ok(Self { kind, root })
    }

    pub fn parse(kind: MetaKind, xml: &str) -> Result<Self> {
        let root = Node::parse(xml)?;
        ensure!(
            root.tag == kind.schema().2,
            "Unexpected XML root {}",
            root.tag
        );
        Ok(Self { kind, root })
    }
}

#[derive(Clone, Debug, Default)]
pub struct BuildOptions {
    pub spawn_names: bool,
    pub ox_inventory: bool,
    pub inventory_items: BTreeMap<String, InventoryItem>,
}

#[derive(Clone, Debug)]
pub struct InventoryItem {
    pub label: String,
    pub weight: u32,
}

impl WeaponEntry {
    fn inventory_throwable(&self) -> bool {
        self.info
            .field("Group")
            .eq_ignore_ascii_case("GROUP_THROWN")
            || self
                .info
                .field("WeaponFlags")
                .split_ascii_whitespace()
                .any(|flag| flag.eq_ignore_ascii_case("Thrown"))
    }

    pub fn inventory_ammo(&self) -> Option<&'static str> {
        use crate::BaseWeapon as Base;
        let group = self.info.field("Group").to_ascii_uppercase();
        if self.inventory_throwable()
            || group == "GROUP_MELEE"
            || group == "GROUP_UNARMED"
            || self.info.field("FireType").eq_ignore_ascii_case("MELEE")
        {
            return None;
        }
        if let Some(base) = self.base_weapon {
            let ammo = match base {
                Base::Pistol | Base::CombatPistol | Base::AppPistol | Base::Smg | Base::MiniSmg => {
                    "ammo-9"
                }
                Base::Pistol50 => "ammo-50",
                Base::HeavyPistol | Base::SnsPistol | Base::MicroSmg => "ammo-45",
                Base::Revolver => "ammo-44",
                Base::AssaultRifle | Base::CompactRifle | Base::Mg => "ammo-rifle2",
                Base::AssaultSmg
                | Base::CarbineRifle
                | Base::AdvancedRifle
                | Base::SpecialCarbine
                | Base::CombatMg => "ammo-rifle",
                Base::PumpShotgun | Base::AssaultShotgun | Base::SawedOffShotgun => "ammo-shotgun",
                Base::SniperRifle | Base::MarksmanRifle => "ammo-sniper",
                Base::HeavySniper => "ammo-heavysniper",
                Base::Bat | Base::Crowbar | Base::Ball => return None,
                _ => "",
            };
            if !ammo.is_empty() {
                return Some(ammo);
            }
        }
        let ammo = self
            .info
            .child("AmmoInfo")
            .map(|node| node.attr("ref").unwrap_or(&node.text))
            .unwrap_or_default()
            .to_ascii_uppercase();
        match ammo.as_str() {
            "AMMO_RPG" | "AMMO_HOMINGLAUNCHER" => return Some("ammo-rocket"),
            "AMMO_GRENADELAUNCHER" | "AMMO_GRENADELAUNCHER_SMOKE" | "AMMO_COMPACTLAUNCHER" => {
                return Some("ammo-grenade");
            }
            "AMMO_EMPLAUNCHER" | "AMMO_EMPLAUNCHER_XM3" => return Some("ammo-emp"),
            "AMMO_FIREWORK" => return Some("ammo-firework"),
            "AMMO_FLAREGUN" => return Some("ammo-flare"),
            "AMMO_MUSKET" => return Some("ammo-musket"),
            "AMMO_RAILGUN" | "AMMO_RAILGUNXM3" => return Some("ammo-railgun"),
            _ => {}
        }
        let id = self.info.field("Name").to_ascii_uppercase();
        let audio = self.info.field("Audio").to_ascii_uppercase();
        let base_id = self
            .base_weapon
            .and_then(Base::legacy_weapon_name)
            .unwrap_or(&id);
        let model_hint = base_id.strip_prefix("WEAPON_").unwrap_or(base_id);
        let sound_hint = audio.strip_prefix("AUDIO_ITEM_").unwrap_or(&audio);
        for hint in [model_hint, sound_hint] {
            match hint {
                "PISTOL50" => return Some("ammo-50"),
                "HEAVYPISTOL" | "SNSPISTOL" | "SNSPISTOL_MK2" | "MICROSMG" => {
                    return Some("ammo-45");
                }
                "REVOLVER" | "REVOLVER_MK2" | "NAVYREVOLVER" => return Some("ammo-44"),
                "MARKSMANPISTOL" => return Some("ammo-22"),
                "HEAVYSNIPER" | "HEAVYSNIPER_MK2" => return Some("ammo-heavysniper"),
                "ASSAULTRIFLE" | "ASSAULTRIFLE_MK2" | "MG" | "MINIGUN" => {
                    return Some("ammo-rifle2");
                }
                "ASSAULTSMG" => return Some("ammo-rifle"),
                _ => {}
            }
        }
        match ammo.as_str() {
            "AMMO_PISTOL" | "AMMO_SMG" => Some("ammo-9"),
            "AMMO_RIFLE" | "AMMO_MG" => Some("ammo-rifle"),
            "AMMO_SHOTGUN" => Some("ammo-shotgun"),
            "AMMO_SNIPER" => Some("ammo-sniper"),
            _ => match group.as_str() {
                "GROUP_PISTOL" | "GROUP_SMG" => Some("ammo-9"),
                "GROUP_RIFLE" | "GROUP_MG" => Some("ammo-rifle"),
                "GROUP_SHOTGUN" => Some("ammo-shotgun"),
                "GROUP_SNIPER" => Some("ammo-sniper"),
                _ => None,
            },
        }
    }

    pub fn inventory_item(&self) -> InventoryItem {
        let id = self.info.field("Name");
        let label = id
            .strip_prefix("WEAPON_")
            .unwrap_or(id)
            .split('_')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                chars.next().unwrap_or_default().to_uppercase().to_string()
                    + &chars.as_str().to_lowercase()
            })
            .collect::<Vec<_>>()
            .join(" ");
        InventoryItem {
            label,
            weight: if self.info.child("AmmoInfo").is_some_and(|node| {
                node.attributes
                    .iter()
                    .any(|(key, value)| key == "ref" && value == "AMMO_BALL")
            }) {
                150
            } else {
                1000
            },
        }
    }
}

fn escape_inventory_label(label: &str) -> String {
    let mut escaped = String::new();
    for ch in label.chars() {
        match ch {
            '\\' | '\'' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            ch if ch.is_ascii_control() => escaped.push_str(&format!("\\{:03}", ch as u32)),
            ch => escaped.push(ch),
        }
    }
    escaped
}

pub struct ExportGuide {
    pub instructions: String,
    pub inventory_entries: Option<String>,
}

pub(crate) fn export_resource_name(destination: &Path, zip: bool) -> Result<&str> {
    let name = if zip {
        destination.file_stem()
    } else {
        destination.file_name()
    };
    let name = name
        .and_then(|name| name.to_str())
        .context("Choose a resource name")?;
    ensure!(
        !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        "Use only letters, numbers, hyphens, and underscores in the resource name"
    );
    Ok(name)
}

#[derive(Default)]
struct MergeIndex {
    tags: HashMap<String, usize>,
    keys: HashMap<String, usize>,
    names: HashMap<String, usize>,
}

impl MergeIndex {
    fn insert(&mut self, node: &Node, index: usize, named_mode: bool) {
        if node.tag != "Item" {
            self.tags.entry(node.tag.clone()).or_insert(index);
        } else if let Some(key) = node.attr("key") {
            self.keys.entry(key.to_owned()).or_insert(index);
        } else if named_mode {
            let name = node.field("Name");
            if !name.is_empty() {
                self.names.entry(name.to_owned()).or_insert(index);
            }
        }
    }
}

// Merge keyed containers by identity, and preserve list order at the first occurrence.
fn merge(target: &mut Node, incoming: Node, path: &str) -> Result<()> {
    ensure!(
        target.attributes == incoming.attributes && target.text == incoming.text,
        "Two metadata files define different values for {path}. Review the matching entries before exporting."
    );
    let named_mode = matches!(
        path,
        "/MovementModes" | "/MovementModes/Item/MovementModes" | "/MovementModeUnholsterData"
    );
    let use_index = target.children.len() + incoming.children.len() > 16;
    let plain_items =
        !named_mode && !matches!(path, "/SlotNavigateOrder" | "/SlotBestOrder" | "/Infos");
    if plain_items
        && incoming
            .children
            .iter()
            .all(|n| n.tag == "Item" && n.attr("key").is_none())
    {
        if use_index && incoming.children.len() > 1 {
            let mut seen = std::collections::HashSet::new();
            seen.extend(target.children.iter());
            let mut additions = Vec::new();
            for child in &incoming.children {
                if seen.insert(child) {
                    additions.push(child.clone());
                }
            }
            target.children.extend(additions);
        } else {
            for child in incoming.children {
                if !target.children.contains(&child) {
                    target.children.push(child);
                }
            }
        }
        return Ok(());
    }
    let mut index = MergeIndex::default();
    if use_index {
        for (idx, node) in target.children.iter().enumerate() {
            index.insert(node, idx, named_mode);
        }
    }
    for child in incoming.children {
        let existing_idx = if use_index && child.tag != "Item" {
            index.tags.get(&child.tag).copied()
        } else if use_index && let Some(key) = child.attr("key") {
            index.keys.get(key).copied()
        } else if use_index && named_mode && !child.field("Name").is_empty() {
            index.names.get(child.field("Name")).copied()
        } else {
            target.children.iter().position(|node| {
                if node.tag != child.tag {
                    return false;
                }
                if node.tag != "Item" {
                    return true;
                }
                if let Some(key) = child.attr("key") {
                    return node.attr("key") == Some(key);
                }
                if named_mode {
                    let name = child.field("Name");
                    return !name.is_empty() && node.field("Name") == name;
                }
                matches!(path, "/SlotNavigateOrder" | "/SlotBestOrder" | "/Infos")
                    && child.attributes.is_empty()
                    && node.attributes.is_empty()
                    && !child.children.is_empty()
                    && !node.children.is_empty()
                    && child
                        .children
                        .iter()
                        .all(|field| matches!(field.tag.as_str(), "Infos" | "WeaponSlots"))
                    && node
                        .children
                        .iter()
                        .all(|field| matches!(field.tag.as_str(), "Infos" | "WeaponSlots"))
            })
        };
        if let Some(idx) = existing_idx {
            let child_path = format!("{path}/{}", child.tag);
            merge(&mut target.children[idx], child, &child_path)?;
        } else if !target.children.contains(&child) {
            if use_index {
                index.insert(&child, target.children.len(), named_mode);
            }
            target.children.push(child);
        }
    }
    Ok(())
}

fn list<'a>(parent: &'a mut Node, name: &str) -> &'a mut Vec<Node> {
    if let Some(index) = parent.children.iter().position(|node| node.tag == name) {
        return &mut parent.children[index].children;
    }
    parent.children.push(Node::new(name));
    &mut parent.children.last_mut().unwrap().children
}

fn weapon_groups(root: &mut Node) -> &mut Vec<Node> {
    list(root, "Infos")
}

fn normalize_slots(root: &mut Node) -> Result<()> {
    for section in root
        .children
        .iter_mut()
        .filter(|node| matches!(node.tag.as_str(), "SlotNavigateOrder" | "SlotBestOrder"))
    {
        let mut used = BTreeSet::new();
        let mut next_order = BTreeMap::new();
        let mut names = BTreeSet::new();
        for group in &mut section.children {
            for item in list(group, "WeaponSlots") {
                let name = item.field("Entry").to_ascii_lowercase();
                ensure!(
                    name.is_empty() || names.insert(name),
                    "More than one entry uses weapon slot {}. Check the weapon slot assignments.",
                    item.field("Entry")
                );
                if let Some(order) = item
                    .children
                    .iter_mut()
                    .find(|node| node.tag == "OrderNumber")
                    && let Some((_, value)) =
                        order.attributes.iter_mut().find(|(key, _)| key == "value")
                {
                    let requested: u32 = value.parse()?;
                    let mut number = *next_order.get(&requested).unwrap_or(&requested);
                    while !used.insert(number) {
                        number = number.checked_add(1).context("Slot order overflow")?;
                    }
                    next_order.insert(requested, number.saturating_add(1));
                    *value = number.to_string();
                }
            }
        }
    }
    Ok(())
}

pub fn hash_name(name: &str) -> u32 {
    if let Some(value) = name
        .strip_prefix("0x")
        .or_else(|| name.strip_prefix("0X"))
        .or_else(|| name.strip_prefix("hash_"))
        && let Ok(hash) = u32::from_str_radix(value, 16)
    {
        return hash;
    }
    let mut hash = 0_u32;
    for byte in name.bytes() {
        hash = hash.wrapping_add(u32::from(byte.to_ascii_lowercase()));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

fn validate_names<'a>(entries: impl Iterator<Item = &'a Node>, kind: &str) -> Result<()> {
    let mut hashes = BTreeMap::new();
    for entry in entries {
        let name = entry.field("Name");
        ensure!(!name.is_empty(), "Missing {kind} name");
        if let Some(other) = hashes.insert(hash_name(name), name) {
            bail!(
                "The {kind} IDs {other} and {name} resolve to the same game ID. Give one a unique ID."
            );
        }
    }
    Ok(())
}

fn assets_by_model(assets: &BTreeSet<String>) -> BTreeMap<String, Vec<String>> {
    let mut indexed = BTreeMap::<String, Vec<String>>::new();
    for file in assets {
        let Some((stem, _)) = file.rsplit_once('.') else {
            continue;
        };
        let stem = stem.to_ascii_lowercase();
        if let Some(base) = stem
            .strip_suffix("_hi")
            .or_else(|| stem.strip_suffix("+hi"))
        {
            indexed
                .entry(base.to_owned())
                .or_default()
                .push(file.clone());
        }
        indexed.entry(stem).or_default().push(file.clone());
    }
    indexed
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct SourceLayout {
    weapons: std::ops::Range<usize>,
    components: std::ops::Range<usize>,
    weapon_positions: Vec<(usize, usize)>,
    component_positions: Vec<usize>,
}
impl SourceLayout {
    fn capture(file: &mut MetaFile, weapon_start: usize, component_start: usize) -> Self {
        let mut weapon_positions = Vec::new();
        let mut component_positions = Vec::new();
        match file.kind {
            MetaKind::Weapons | MetaKind::WeaponPatch => {
                for (group, node) in weapon_groups(&mut file.root).iter_mut().enumerate() {
                    for (index, node) in list(node, "Infos").iter().enumerate() {
                        if node.attr("type") == Some("CWeaponInfo") {
                            weapon_positions.push((group, index));
                        }
                    }
                }
            }
            MetaKind::Components => {
                for (index, node) in list(&mut file.root, "Infos").iter().enumerate() {
                    if node.tag == "Item" {
                        component_positions.push(index);
                    }
                }
            }
            _ => {}
        }
        Self {
            weapons: weapon_start..weapon_start + weapon_positions.len(),
            components: component_start..component_start + component_positions.len(),
            weapon_positions,
            component_positions,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComponentKind {
    Magazine,
    Scope,
    SecondaryScope,
    Suppressor,
    MuzzleBrake,
    Grip,
    Flashlight,
    Barrel,
}

impl ComponentKind {
    pub const ALL: [Self; 8] = [
        Self::Magazine,
        Self::Scope,
        Self::SecondaryScope,
        Self::Suppressor,
        Self::MuzzleBrake,
        Self::Grip,
        Self::Flashlight,
        Self::Barrel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Magazine => "Magazine",
            Self::Scope => "Scope",
            Self::SecondaryScope => "Secondary scope",
            Self::Suppressor => "Suppressor",
            Self::MuzzleBrake => "Muzzle brake",
            Self::Grip => "Grip",
            Self::Flashlight => "Flashlight",
            Self::Barrel => "Barrel",
        }
    }

    pub fn weapon_bone(self) -> &'static str {
        match self {
            Self::Magazine => "WAPClip",
            Self::Scope => "WAPScop",
            Self::SecondaryScope => "WAPScop_2",
            Self::Suppressor | Self::MuzzleBrake => "WAPSupp",
            Self::Grip => "WAPGrip",
            Self::Flashlight => "WAPFlsh",
            Self::Barrel => "WAPBarrel",
        }
    }

    fn preset(self) -> Node {
        static PRESETS: std::sync::OnceLock<Node> = std::sync::OnceLock::new();
        let key = format!(
            "{:?}",
            if self == Self::SecondaryScope {
                Self::Scope
            } else {
                self
            }
        );
        let mut item = PRESETS
            .get_or_init(|| {
                Node::parse(include_str!("component_presets.xml"))
                    .expect("Bundled component presets are valid XML")
            })
            .children
            .iter()
            .find(|item| item.attr("key") == Some(&key))
            .expect("Every component kind has a bundled preset")
            .clone();
        item.attributes.retain(|(name, _)| name != "key");
        item
    }

    fn id_suffix(self) -> &'static str {
        match self {
            Self::Magazine => "CLIP",
            Self::Scope | Self::SecondaryScope => "SCOPE",
            Self::Suppressor => "SUPP",
            Self::MuzzleBrake => "MUZZLE",
            Self::Grip => "GRIP",
            Self::Flashlight => "FLSH",
            Self::Barrel => "BARREL",
        }
    }
}

impl WeaponPackProject {
    pub fn link_component(
        &mut self,
        weapon_index: usize,
        kind: ComponentKind,
        asset: &str,
    ) -> Result<String> {
        asset_name(asset)?;
        let (model, extension) = asset.rsplit_once('.').context("Choose a component .ydr")?;
        ensure!(
            extension.eq_ignore_ascii_case("ydr") && self.assets.contains(asset),
            "Choose a component .ydr from the project assets"
        );
        let weapon = &self
            .weapons
            .get(weapon_index)
            .context("Select a weapon")?
            .info;
        let weapon_model = weapon.field("Model");
        ensure!(
            !model.eq_ignore_ascii_case(weapon_model)
                && !model.to_ascii_lowercase().ends_with("_hi")
                && !model.to_ascii_lowercase().ends_with("+hi"),
            "Choose a component model, separate from the main weapon model"
        );
        // Some stock weapons use a secondary scope or combined light/laser mount.
        let mut bone = kind.weapon_bone();
        if let Some(points) = weapon.child("AttachPoints") {
            let alternate = match kind {
                ComponentKind::Scope => "WAPScop_2",
                ComponentKind::Flashlight => "WAPFlshLasr",
                _ => bone,
            };
            if !points
                .children
                .iter()
                .any(|point| point.field("AttachBone").eq_ignore_ascii_case(bone))
                && points
                    .children
                    .iter()
                    .any(|point| point.field("AttachBone").eq_ignore_ascii_case(alternate))
            {
                bone = alternate;
            }
        }
        let points = weapon
            .child("AttachPoints")
            .into_iter()
            .flat_map(|node| &node.children);
        let linked_components = points
            .filter(|point| point.field("AttachBone").eq_ignore_ascii_case(bone))
            .filter_map(|point| point.child("Components"))
            .flat_map(|list| &list.children)
            .collect::<Vec<_>>();
        for reference in &linked_components {
            if self.components.iter().any(|component| {
                component
                    .info
                    .field("Name")
                    .eq_ignore_ascii_case(reference.field("Name"))
                    && component.info.field("Model").eq_ignore_ascii_case(model)
            }) {
                return Ok(reference.field("Name").to_owned());
            }
        }
        let is_default = kind == ComponentKind::Magazine
            && !linked_components.iter().any(|reference| {
                reference
                    .child("Default")
                    .and_then(|node| node.attr("value"))
                    == Some("true")
            });
        let weapon_name = weapon.field("Name").to_ascii_uppercase();
        let stem = weapon_name.strip_prefix("WEAPON_").unwrap_or(&weapon_name);
        ensure!(
            !stem.is_empty() && stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
            "Give the weapon a valid identifier before linking a component"
        );
        let hashes = self
            .components
            .iter()
            .map(|entry| hash_name(entry.info.field("Name")))
            .chain(
                linked_components
                    .iter()
                    .map(|entry| hash_name(entry.field("Name"))),
            )
            .collect::<BTreeSet<_>>();
        let name = (1..=hashes.len() + 1)
            .map(|slot| format!("COMPONENT_VWS_{stem}_{}_{slot:02}", kind.id_suffix()))
            .find(|name| !hashes.contains(&hash_name(name)))
            .context("Could not generate a unique component ID")?;
        let capacity = weapon
            .child("ClipSize")
            .and_then(|node| node.attr("value"))
            .and_then(|value| value.parse::<u16>().ok())
            .filter(|&value| value > 0)
            .unwrap_or(1);
        let mut component = kind.preset();
        component.children.insert(0, text("Model", model));
        component.children.insert(0, text("Name", &name));
        if kind == ComponentKind::Magazine {
            component.children.push(text("WeaponAttachBone", bone));
            for field in &mut component.children {
                match field.tag.as_str() {
                    "ClipSize" => field.attributes = vec![("value".into(), capacity.to_string())],
                    "LocName" if !is_default => field.text = "WCT_CLIP2".into(),
                    "LocDesc" if !is_default => field.text = "WCD_CLIP2".into(),
                    _ => {}
                }
            }
        }
        let mut root = Node::new(MetaKind::Components.schema().2);
        list(&mut root, "Infos").push(component);
        self.add_metadata(MetaFile {
            kind: MetaKind::Components,
            root,
        });

        self.add_model_archetype(model, model, None);
        let points = list(&mut self.weapons[weapon_index].info, "AttachPoints");
        let point = points
            .iter()
            .position(|point| point.field("AttachBone").eq_ignore_ascii_case(bone))
            .unwrap_or_else(|| {
                let mut point = Node::new("Item");
                point.children.push(text("AttachBone", bone));
                points.push(point);
                points.len() - 1
            });
        let mut reference = Node::new("Item");
        reference
            .children
            .extend([text("Name", &name), value("Default", is_default)]);
        list(&mut points[point], "Components").push(reference);
        Ok(name)
    }

    pub fn set_default_magazine(
        &mut self,
        weapon_index: usize,
        point_index: usize,
        component_index: usize,
    ) -> Result<()> {
        let weapon = &mut self
            .weapons
            .get_mut(weapon_index)
            .context("Select a weapon")?
            .info;
        let points = weapon
            .children
            .iter_mut()
            .find(|node| node.tag == "AttachPoints")
            .context("This weapon has no attachment points")?;
        let is_clip_point =
            |point: &Node| point.field("AttachBone").eq_ignore_ascii_case("WAPClip");
        let selected = points
            .children
            .get(point_index)
            .filter(|point| is_clip_point(point))
            .and_then(|point| point.child("Components"))
            .and_then(|components| components.children.get(component_index))
            .context("Select a magazine attachment")?;
        ensure!(
            !selected.field("Name").is_empty(),
            "The magazine needs a component ID"
        );

        // Imported weapons can have multiple WAPClip entries.
        for (pi, point) in points.children.iter_mut().enumerate() {
            if !is_clip_point(point) {
                continue;
            }
            if let Some(components) = point
                .children
                .iter_mut()
                .find(|node| node.tag == "Components")
            {
                for (ci, reference) in components.children.iter_mut().enumerate() {
                    let is_default = (pi, ci) == (point_index, component_index);
                    let mut flag = Node::new("Default");
                    flag.attributes
                        .push(("value".into(), is_default.to_string()));
                    if let Some(existing) = reference
                        .children
                        .iter_mut()
                        .find(|node| node.tag == "Default")
                    {
                        *existing = flag;
                    } else {
                        reference.children.push(flag);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn add_metadata(&mut self, file: MetaFile) {
        self.add_indexed_metadata(file, &assets_by_model(&self.assets));
    }

    fn add_indexed_metadata(&mut self, mut file: MetaFile, assets: &BTreeMap<String, Vec<String>>) {
        let model_assets = |info: &Node| {
            assets
                .get(&info.field("Model").to_ascii_lowercase())
                .cloned()
                .unwrap_or_default()
        };
        match file.kind {
            MetaKind::Weapons | MetaKind::WeaponPatch => {
                for group in weapon_groups(&mut file.root) {
                    list(group, "Infos").retain_mut(|info| {
                        if info.attr("type") != Some("CWeaponInfo") {
                            return true;
                        }
                        self.weapons.push(WeaponEntry {
                            patch: file.kind == MetaKind::WeaponPatch,
                            template: None,
                            base_weapon: None,
                            sidebar_class: None,
                            sidebar_folder: None,
                            assets: model_assets(info),
                            info: std::mem::replace(info, Node::new("")),
                        });
                        false
                    });
                }
            }
            MetaKind::Components => {
                list(&mut file.root, "Infos").retain_mut(|info| {
                    if info.tag != "Item" {
                        return true;
                    }
                    self.components.push(ComponentEntry {
                        assets: model_assets(info),
                        info: std::mem::replace(info, Node::new("")),
                    });
                    false
                });
            }
            _ => {}
        }
        self.metadata.push(file);
    }

    pub(crate) fn validate_source_layout(&self) -> Result<()> {
        let Some(layout) = &self.source_layout else {
            return Ok(());
        };
        ensure!(
            layout.len() <= self.metadata.len(),
            "Invalid imported metadata layout"
        );
        let (mut weapon_end, mut component_end) = (0, 0);
        for file in layout {
            ensure!(
                file.weapons.start == weapon_end
                    && file.weapons.end <= self.weapons.len()
                    && file.weapons.end.checked_sub(weapon_end)
                        == Some(file.weapon_positions.len()),
                "Invalid source weapon positions"
            );
            ensure!(
                file.components.start == component_end
                    && file.components.end <= self.components.len()
                    && file.components.end.checked_sub(component_end)
                        == Some(file.component_positions.len()),
                "Invalid source component positions"
            );
            weapon_end = file.weapons.end;
            component_end = file.components.end;
        }
        Ok(())
    }

    pub fn remove_weapon(&mut self, index: usize) -> Result<()> {
        ensure!(
            index < self.weapons.len(),
            "Weapon is no longer in this project"
        );
        self.validate_source_layout()?;
        if let Some(layout) = &mut self.source_layout {
            for file in layout {
                if file.weapons.contains(&index) {
                    let (group, position) =
                        file.weapon_positions.remove(index - file.weapons.start);
                    for (other_group, other_position) in &mut file.weapon_positions {
                        if *other_group == group && *other_position > position {
                            *other_position -= 1;
                        }
                    }
                }
                if file.weapons.start > index {
                    file.weapons.start -= 1;
                }
                if file.weapons.end > index {
                    file.weapons.end -= 1;
                }
            }
        }
        let removed = self.weapons.remove(index);
        let name = removed.info.field("Name");
        if !self
            .weapons
            .iter()
            .any(|entry| entry.info.field("Name").eq_ignore_ascii_case(name))
        {
            let generated_start = self.source_layout.as_ref().map_or(0, Vec::len);
            // Only remove the exact standalone block our builder generated. Other
            // personality files may contain shared or hand-edited movement modes.
            // The last reference may be an imported patch without a base weapon.
            for base in [crate::BaseWeapon::Bat, crate::BaseWeapon::Crowbar] {
                if let Some(personality) = Self::melee_personality(name, base)
                    && let Some(offset) = self.metadata[generated_start..]
                        .iter()
                        .rposition(|file| *file == personality)
                {
                    self.metadata.remove(generated_start + offset);
                }
            }
            for file in &mut self.metadata[generated_start..] {
                if file.kind == MetaKind::Animations
                    && let Some(sets) = file
                        .root
                        .children
                        .iter_mut()
                        .find(|node| node.tag == "WeaponAnimationsSets")
                {
                    for set in &mut sets.children {
                        for animations in &mut set.children {
                            if animations.tag == "WeaponAnimations" {
                                animations.children.retain(|entry| {
                                    !entry
                                        .attr("key")
                                        .is_some_and(|key| key.eq_ignore_ascii_case(name))
                                });
                            }
                        }
                        set.children.retain(|node| {
                            node.tag != "WeaponAnimations" || !node.children.is_empty()
                        });
                    }
                    sets.children.retain(|set| !set.children.is_empty());
                }
            }
        }
        let slot = removed.info.field("Slot");
        if !slot.is_empty()
            && !self
                .weapons
                .iter()
                .any(|entry| entry.info.field("Slot").eq_ignore_ascii_case(slot))
        {
            for file in &mut self.metadata {
                for section in &mut file.root.children {
                    if matches!(section.tag.as_str(), "SlotNavigateOrder" | "SlotBestOrder") {
                        for group in &mut section.children {
                            if let Some(slots) = group
                                .children
                                .iter_mut()
                                .find(|node| node.tag == "WeaponSlots")
                            {
                                slots.children.retain(|entry| {
                                    !entry.field("Entry").eq_ignore_ascii_case(slot)
                                });
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub fn compile(&self) -> Result<BTreeMap<String, String>> {
        let mut files = match &self.source_layout {
            Some(layout) => self.compile_source_layout(layout)?,
            None => self.compile_merged()?,
        };
        if !self.author.is_empty() {
            let author = self
                .author
                .replace('\\', "\\\\")
                .replace('\'', "\\'")
                .replace(['\r', '\n'], " ");
            if let Some(manifest) = files.get_mut("fxmanifest.lua") {
                manifest.push_str(&format!("\nauthor '{author}'\n"));
            }
        }
        Ok(files)
    }

    fn compile_source_layout(&self, layout: &[SourceLayout]) -> Result<BTreeMap<String, String>> {
        let mut output = BTreeMap::new();
        let mut manifest_groups = Vec::new();
        let mut weapon_end = 0;
        let mut component_end = 0;
        for (index, (file, entries)) in self.metadata.iter().zip(layout).enumerate() {
            let mut root = file.root.clone();
            if !entries.weapons.is_empty() {
                let weapons = self
                    .weapons
                    .get(entries.weapons.clone())
                    .context("Invalid source weapon range")?;
                let groups = weapon_groups(&mut root);
                ensure!(
                    weapons.len() == entries.weapon_positions.len(),
                    "Invalid weapon positions"
                );
                for (entry, &(group, position)) in weapons.iter().zip(&entries.weapon_positions) {
                    let group = groups
                        .get_mut(group)
                        .context("Missing source weapon group")?;
                    let items = list(group, "Infos");
                    ensure!(position <= items.len(), "Invalid weapon position");
                    items.insert(position, entry.info.clone());
                }
            }
            if !entries.components.is_empty() {
                let components = self
                    .components
                    .get(entries.components.clone())
                    .context("Invalid source component range")?;
                ensure!(
                    components.len() == entries.component_positions.len(),
                    "Invalid component positions"
                );
                let items = list(&mut root, "Infos");
                for (entry, &position) in components.iter().zip(&entries.component_positions) {
                    ensure!(position <= items.len(), "Invalid component position");
                    items.insert(position, entry.info.clone());
                }
            }
            weapon_end = entries.weapons.end;
            component_end = entries.components.end;
            let name = file.kind.schema().0;
            let directory = metadata_group(&mut manifest_groups, file.kind);
            let path = format!("{directory}/{index:08}_{name}");
            output.insert(path, root.xml()?);
        }
        let metadata = self
            .metadata
            .get(layout.len()..)
            .context("Invalid imported metadata layout")?;
        let weapons = self
            .weapons
            .get(weapon_end..)
            .context("Invalid imported weapon layout")?;
        let components = self
            .components
            .get(component_end..)
            .context("Invalid imported component layout")?;
        for (kind, root) in Self::merged_documents(metadata, weapons, components)? {
            let directory = metadata_group(&mut manifest_groups, kind);
            let index = output.len();
            output.insert(
                format!("{directory}/{index:08}_{}", kind.schema().0),
                merged_xml(kind, &root, weapons, components)?,
            );
        }
        output.insert("fxmanifest.lua".into(), export_manifest(&manifest_groups));
        Ok(output)
    }

    fn merged_documents(
        metadata: &[MetaFile],
        weapons: &[WeaponEntry],
        components: &[ComponentEntry],
    ) -> Result<BTreeMap<MetaKind, Node>> {
        validate_names(weapons.iter().map(|entry| &entry.info), "weapon")?;
        validate_names(components.iter().map(|entry| &entry.info), "component")?;
        let mut documents = BTreeMap::new();
        for file in metadata {
            ensure!(
                file.root.tag == file.kind.schema().2,
                "Unexpected metadata root {}",
                file.root.tag
            );
            if let Some(root) = documents.get_mut(&file.kind) {
                merge(root, file.root.clone(), "")?;
            } else {
                documents.insert(file.kind, file.root.clone());
            }
        }
        for (kind, patch) in [(MetaKind::Weapons, false), (MetaKind::WeaponPatch, true)] {
            if !weapons.iter().any(|entry| entry.patch == patch) {
                continue;
            }
            let root = documents
                .entry(kind)
                .or_insert_with(|| Node::new(kind.schema().2));
            let groups = weapon_groups(root);
            if groups.is_empty() {
                groups.push(Node::new("Item"));
            }
            list(&mut groups[0], "Infos");
        }
        if !components.is_empty() {
            let root = documents
                .entry(MetaKind::Components)
                .or_insert_with(|| Node::new(MetaKind::Components.schema().2));
            list(root, "Infos");
        }
        if let Some(root) = documents.get_mut(&MetaKind::Weapons) {
            normalize_slots(root)?;
        }
        Ok(documents)
    }

    fn compile_merged(&self) -> Result<BTreeMap<String, String>> {
        let mut manifest_groups = Vec::new();
        let mut output = BTreeMap::new();
        for (kind, root) in Self::merged_documents(&self.metadata, &self.weapons, &self.components)?
        {
            let directory = metadata_group(&mut manifest_groups, kind);
            output.insert(
                format!("{directory}/{}", kind.schema().0),
                merged_xml(kind, &root, &self.weapons, &self.components)?,
            );
        }
        output.insert("fxmanifest.lua".into(), export_manifest(&manifest_groups));
        Ok(output)
    }

    pub fn validation_warnings(&self, folder: &Path) -> Vec<String> {
        let texture_stems: std::collections::HashSet<_> = self
            .assets
            .iter()
            .filter_map(|name| name.rsplit_once('.'))
            .filter(|(_, extension)| extension.eq_ignore_ascii_case("ytd"))
            .map(|(stem, _)| stem.to_ascii_lowercase())
            .collect();
        let mut warnings = Vec::new();
        let mut ydr_checks = Vec::new();
        for asset in &self.assets {
            if let Some((stem, extension)) = asset.rsplit_once('.')
                && extension.eq_ignore_ascii_case("ydr")
            {
                let lower = stem.to_ascii_lowercase();
                if lower.ends_with("_hi")
                    || lower.ends_with("+hi")
                    || texture_stems.contains(&lower)
                {
                    continue;
                }
                if asset_name(asset).is_err() {
                    warnings.push(format!("Invalid model filename {asset}."));
                    continue;
                }
                ydr_checks.push((asset.as_str(), stem));
            }
        }
        use rayon::prelude::*;
        let ydr_warnings: Vec<String> = ydr_checks
            .par_iter()
            .filter_map(|&(asset, stem)| {
                match crate::ydr::has_embedded_textures(&folder.join("assets").join(asset)) {
                    Ok(true) => None,
                    Ok(false) => Some(format!(
                        "The model {asset} has no matching external texture ({stem}.ytd) or embedded texture dictionary."
                    )),
                    Err(error) => Some(format!(
                        "Could not check embedded textures in {asset}: {error}."
                    )),
                }
            })
            .collect();
        warnings.extend(ydr_warnings);
        for component in &self.components {
            let bone = component.info.field("WeaponAttachBone");
            if !bone.is_empty()
                && ![
                    "WAPClip",
                    "WAPBarrel",
                    "WAPScop",
                    "WAPScop_2",
                    "WAPFlsh",
                    "WAPFlshLasr",
                    "WAPSupp",
                    "WAPGrip",
                    "WAPAttach",
                ]
                .contains(&bone)
            {
                warnings.push(format!(
                    "The attachment {} uses an unfamiliar mounting point ({bone}). Check that this point exists on the weapon model.",
                    component.info.field("Name")
                ));
            }
        }
        warnings
    }

    pub fn build_zip(
        &self,
        project_folder: &Path,
        destination: &Path,
        options: BuildOptions,
    ) -> Result<ExportGuide> {
        self.zip_progress(project_folder, destination, options, &Default::default())
    }
    pub fn zip_progress(
        &self,
        project_folder: &Path,
        destination: &Path,
        options: BuildOptions,
        progress: &crate::ExportProgress,
    ) -> Result<ExportGuide> {
        use std::io::Write;
        ensure!(!destination.exists(), "Build destination already exists");
        let parent = crate::parent_or_current(destination);
        let name = export_resource_name(destination, true)?;
        let (files, guide) = self.export_files(name, true, &options)?;
        progress.begin(files.len() + self.assets.len());
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        // Reserve storage without extending the logical file. A failed hint
        // leaves normal streaming writes in charge of reporting disk errors.
        #[cfg(windows)]
        {
            use rayon::prelude::*;
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_ALLOCATION_INFO, FileAllocationInfo, SetFileInformationByHandle,
            };
            let assets = project_folder.join("assets");
            let bytes = self
                .assets
                .par_iter()
                .map(|asset| -> Result<i64> {
                    progress.check()?;
                    asset_name(asset)?;
                    Ok(i64::try_from(fs::metadata(assets.join(asset))?.len())?)
                })
                .try_reduce(|| 0, |a, b| a.checked_add(b).context("ZIP too large"))?;
            if bytes >= 64 * 1024 * 1024 {
                let info = FILE_ALLOCATION_INFO {
                    AllocationSize: bytes,
                };
                // SAFETY: the staged handle and typed input remain live for this call.
                unsafe {
                    SetFileInformationByHandle(
                        staged.as_file().as_raw_handle(),
                        FileAllocationInfo,
                        std::ptr::from_ref(&info).cast(),
                        std::mem::size_of_val(&info) as u32,
                    );
                }
            }
        }
        let mut zip = zip::ZipWriter::new_stream(std::io::BufWriter::with_capacity(
            128 * 1024,
            staged.as_file_mut(),
        ));
        let file_options = zip::write::SimpleFileOptions::default();
        for (path, contents) in files {
            progress.step()?;
            zip.start_file(path, file_options)?;
            zip.write_all(contents.as_bytes())?;
        }
        // Overlap disk reads with ZIP checksums and writes. Recycle three
        // buffers so large assets never have to fit in memory.
        std::thread::scope(|scope| -> Result<()> {
            use std::io::Read;
            use std::sync::mpsc::sync_channel;
            let (recycle, free) = sync_channel(3);
            let (send, ready) = sync_channel(3);
            for _ in 0..3 {
                recycle.send(vec![0u8; 2 * 1024 * 1024])?;
            }
            let reader = scope.spawn(move || -> Result<()> {
                for asset in &self.assets {
                    progress.check()?;
                    asset_name(asset)?;
                    let mut file = fs::File::open(project_folder.join("assets").join(asset))
                        .with_context(|| format!("Opening project asset {asset}"))?;
                    let mut first = Some(asset);
                    loop {
                        progress.check()?;
                        let mut buf = free.recv()?;
                        let n = file.read(&mut buf)?;
                        if send.send((first.take(), buf, n)).is_err() {
                            return Ok(());
                        }
                        if n == 0 {
                            break;
                        }
                    }
                }
                Ok(())
            });
            for (start, buf, n) in ready {
                progress.check()?;
                if let Some(asset) = start {
                    progress.step()?;
                    zip.start_file(format!("stream/{asset}"), file_options)?;
                }
                zip.write_all(&buf[..n])?;
                let _ = recycle.send(buf);
            }
            reader
                .join()
                .map_err(|_| anyhow::anyhow!("ZIP reader panicked"))?
        })?;
        zip.finish()?.flush()?;
        progress.check()?;
        staged.persist_noclobber(destination)?;
        Ok(guide)
    }

    pub fn build(
        &self,
        project_folder: &Path,
        destination: &Path,
        options: BuildOptions,
    ) -> Result<ExportGuide> {
        self.folder_progress(
            project_folder,
            destination,
            options,
            &Default::default(),
            false,
        )
    }

    /// Default resource text files, excluding the destination-specific installation guide.
    pub fn preview_files(&self) -> Result<BTreeMap<String, String>> {
        self.compile_with_labels(&BuildOptions::default())
    }

    fn compile_with_labels(&self, options: &BuildOptions) -> Result<BTreeMap<String, String>> {
        let mut files = self.compile()?;
        let mut names_script = String::new();
        let mut registered = BTreeSet::new();
        for weapon in self.weapons.iter().filter(|weapon| !weapon.patch) {
            let id = weapon.info.field("Name");
            let key = weapon.info.field("HumanNameHash");
            let key = if key.is_empty() { id } else { key };
            if !registered.insert(key.to_ascii_uppercase()) {
                continue;
            }
            let label = options
                .inventory_items
                .get(id)
                .map_or_else(|| weapon.inventory_item().label, |item| item.label.clone());
            names_script.push_str(&format!(
                "AddTextEntry('{}', '{}')\n",
                escape_inventory_label(key),
                escape_inventory_label(&label),
            ));
        }
        if !names_script.is_empty() {
            files.insert("cl_weaponnames.lua".into(), names_script);
            files
                .get_mut("fxmanifest.lua")
                .context("Missing resource manifest")?
                .push_str("\nclient_script 'cl_weaponnames.lua'\n");
        }
        Ok(files)
    }

    pub(crate) fn export_files(
        &self,
        name: &str,
        zip: bool,
        options: &BuildOptions,
    ) -> Result<(BTreeMap<String, String>, ExportGuide)> {
        let mut files = self.compile_with_labels(options)?;
        let guide = self.export_guide(name, zip, options)?;
        files.insert("INSTALL.md".into(), guide.instructions.clone());
        if options.spawn_names {
            let names: Vec<_> = self
                .weapons
                .iter()
                .map(|weapon| weapon.info.field("Name"))
                .collect();
            files.insert("spawn-names.txt".into(), names.join("\n") + "\n");
        }
        if let Some(entries) = &guide.inventory_entries {
            files.insert("ox-weapons.lua".into(), entries.clone());
        }
        Ok((files, guide))
    }

    fn export_guide(&self, name: &str, zip: bool, options: &BuildOptions) -> Result<ExportGuide> {
        let target = format!("resources/[weapons]/{name}");
        let first_step = if zip {
            format!(
                "Extract this ZIP into {target}. The fxmanifest.lua file should be directly inside that folder."
            )
        } else {
            format!(
                "Copy the {name} folder to your server's resources/[weapons] folder. Create [weapons] if needed."
            )
        };
        let mut instructions = format!(
            "# Install {name}\n\n1. {first_step}\n2. Add the following line to server.cfg and restart the server.\n\n```cfg\nensure {name}\n```\n"
        );
        let mut entries = String::from(
            "-- Paste these entries inside the existing Weapons table in ox_inventory/data/weapons.lua.\n",
        );
        let add_ons: BTreeSet<_> = self
            .weapons
            .iter()
            .filter(|weapon| !weapon.patch)
            .map(|weapon| weapon.info.field("Name").to_ascii_uppercase())
            .collect();
        let mut seen = BTreeSet::new();
        let mut needs_ammo = Vec::new();
        if !self.weapons.is_empty() {
            instructions.push_str("\n## Weapon IDs\n");
        }
        for weapon in &self.weapons {
            let id = weapon.info.field("Name");
            ensure!(
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
                "Invalid weapon ID in export: {id}"
            );
            let key = id.to_ascii_uppercase();
            if (weapon.patch && add_ons.contains(&key)) || !seen.insert(key) {
                continue;
            }
            let kind = if weapon.patch {
                "base override"
            } else {
                "add-on"
            };
            instructions.push_str(&format!("- `{id}` ({kind})\n"));
            if !options.ox_inventory || weapon.patch {
                continue;
            }
            let details = options
                .inventory_items
                .get(id)
                .cloned()
                .unwrap_or_else(|| weapon.inventory_item());
            let label = escape_inventory_label(&details.label);
            let thrown = weapon.inventory_throwable();
            let melee = weapon.info.field("FireType").eq_ignore_ascii_case("MELEE")
                || weapon
                    .info
                    .field("Group")
                    .eq_ignore_ascii_case("GROUP_MELEE");
            let item = weapon.inventory_ammo();
            entries.push_str(&format!(
                "    ['{id}'] = {{\n        label = '{label}',\n        weight = {},\n",
                details.weight
            ));
            if thrown {
                entries.push_str("        throwable = true,\n");
            } else {
                entries.push_str("        durability = 0.05,\n");
                if let Some(item) = item {
                    entries.push_str(&format!("        ammoname = '{item}',\n"));
                } else if !melee {
                    needs_ammo.push(id);
                    entries.push_str("        -- Set ammoname to your server's ammo item.\n");
                }
            }
            entries.push_str("    },\n");
        }
        let inventory_entries = if options.ox_inventory && !add_ons.is_empty() {
            instructions.push_str("\n## ox_inventory\n\n1. Open your server's ox_inventory/data/weapons.lua.\n2. Paste the entries from ox-weapons.lua inside the existing Weapons table. Keep the rest of that file, and update any existing entries with the same ID.\n3. Review the item weights and ammo names for your server, then restart it.\n");
            if !needs_ammo.is_empty() {
                instructions.push_str(&format!(
                    "\nSet the correct ammo item for: {}.\n",
                    needs_ammo.join(", ")
                ));
            }
            Some(entries)
        } else {
            if options.ox_inventory {
                instructions.push_str("\n## ox_inventory\n\nThis pack has no add-on entries to register. Base overrides keep their existing game IDs.\n");
            }
            None
        };
        Ok(ExportGuide {
            instructions,
            inventory_entries,
        })
    }

    /// Imports a loose weapon replacement and its adjacent streaming assets.
    pub fn import_replacement(meta: &Path, destination: &Path) -> Result<Self> {
        ensure!(!destination.exists(), "Project destination already exists");
        let source = meta.parent().context("Missing source directory")?;
        let name = meta
            .file_stem()
            .and_then(|name| name.to_str())
            .context("Invalid filename")?;
        let file = MetaFile::parse(MetaKind::WeaponPatch, &crate::read_text(meta)?)?;
        let parent = crate::parent_or_current(destination);
        let staged = tempfile::tempdir_in(parent)?;
        let mut project = Self::new(name);
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| asset_name(name).is_ok())
            {
                project.add_asset(staged.path(), &path)?;
            }
        }
        project.add_metadata(file);
        ensure!(
            !project.weapons.is_empty(),
            "No editable weapon entries found"
        );
        project.save(staged.path())?;
        fs::rename(staged.path(), destination)?;
        Ok(project)
    }
    pub fn import(resource: &Path, destination: &Path) -> Result<Self> {
        ensure!(!destination.exists(), "Project destination already exists");
        let parent = crate::parent_or_current(destination);
        let name = resource
            .file_name()
            .and_then(|name| name.to_str())
            .context("Missing resource folder name")?;
        let manifest = crate::read_text(resource.join("fxmanifest.lua"))?;
        let declarations = data_files(&manifest)?;
        ensure!(
            !declarations.is_empty(),
            "Manifest contains no supported literal weapon metadata declarations"
        );
        let mut project = Self::new(name);
        let staged = tempfile::tempdir_in(parent)?;
        let stream = resource.join("stream");
        let assets = staged.path().join("assets");
        if stream.is_dir() {
            ensure!(
                !fs::symlink_metadata(&stream)?.file_type().is_symlink(),
                "Symlinked stream folder"
            );
            fs::create_dir(&assets)?;
        }
        let mut copied = BTreeMap::<String, (String, std::path::PathBuf)>::new();
        let mut patterns = GlobSetBuilder::new();
        for (_, pattern) in &declarations {
            patterns.add(
                GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .case_insensitive(true)
                    .build()?,
            );
        }
        let patterns = patterns.build()?;
        let mut candidates = Vec::new();
        let mut matches_by_declaration = vec![Vec::new(); declarations.len()];
        let mut matches = Vec::new();
        for entry in WalkDir::new(resource).min_depth(1).sort_by_file_name() {
            let entry = entry?;
            if entry.file_type().is_file() {
                let relative = entry.path().strip_prefix(resource)?;
                if entry.path().starts_with(&stream)
                    && entry.path().extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("ydr") || e.eq_ignore_ascii_case("ytd")
                    })
                {
                    let name = entry
                        .file_name()
                        .to_str()
                        .context("Expected a UTF-8 asset filename")?;
                    asset_name(name)?;
                    if let Some((previous, path)) = copied.get(&name.to_ascii_lowercase()) {
                        ensure!(
                            previous == name && crate::same_file_contents(path, entry.path())?,
                            "Conflicting asset {name}"
                        );
                    } else {
                        copied.insert(
                            name.to_ascii_lowercase(),
                            (name.to_owned(), entry.path().to_owned()),
                        );
                        project.assets.insert(name.to_owned());
                    }
                }
                patterns.matches_into(relative, &mut matches);
                if !matches.is_empty() {
                    for &declaration in &matches {
                        matches_by_declaration[declaration].push(candidates.len());
                    }
                    candidates.push(relative.to_owned());
                }
            }
        }
        if !copied.is_empty() {
            use rayon::prelude::*;
            // Keep native file copies and limit competing writes on the same disk.
            let files = copied.into_values().collect::<Vec<_>>();
            files
                .par_chunks(files.len().div_ceil(4))
                .try_for_each(|chunk| -> Result<()> {
                    for (name, path) in chunk {
                        fs::copy(path, assets.join(name))?;
                    }
                    Ok(())
                })?;
        }
        let asset_index = assets_by_model(&project.assets);
        let mut parsed = BTreeSet::new();
        let mut layout = Vec::new();
        for ((kind, pattern), matches) in declarations.into_iter().zip(matches_by_declaration) {
            ensure!(
                !matches.is_empty() || pattern.contains(['*', '?']),
                "No files match {pattern}"
            );
            for index in matches {
                if !parsed.insert((kind, index)) {
                    continue;
                }
                let relative = &candidates[index];
                let mut file = MetaFile::parse(kind, &crate::read_text(resource.join(relative))?)
                    .with_context(|| format!("Parsing {}", relative.display()))?;
                layout.push(SourceLayout::capture(
                    &mut file,
                    project.weapons.len(),
                    project.components.len(),
                ));
                project.add_indexed_metadata(file, &asset_index);
            }
        }
        ensure!(
            !project.metadata.is_empty(),
            "No weapon metadata files matched the manifest"
        );
        if Self::merged_documents(&project.metadata, &project.weapons, &project.components).is_err()
        {
            project.source_layout = Some(layout);
        }
        project.save(staged.path())?;
        fs::rename(staged.path(), destination)?;
        Ok(project)
    }
}

// Stream the project-owned definitions directly after their container's metadata.
fn merged_xml(
    kind: MetaKind,
    root: &Node,
    weapons: &[WeaponEntry],
    components: &[ComponentEntry],
) -> Result<String> {
    let (parent, entries): (_, Vec<_>) = match kind {
        MetaKind::Weapons | MetaKind::WeaponPatch => (
            root.child("Infos")
                .and_then(|infos| infos.children.first())
                .and_then(|group| group.child("Infos")),
            weapons
                .iter()
                .filter(|entry| entry.patch == (kind == MetaKind::WeaponPatch))
                .map(|entry| &entry.info)
                .collect(),
        ),
        MetaKind::Components => (
            root.child("Infos"),
            components.iter().map(|entry| &entry.info).collect(),
        ),
        _ => return root.xml(),
    };
    ensure!(
        entries.is_empty() || parent.is_some(),
        "Missing metadata entry container"
    );
    root.xml_with_entries(parent, &entries)
}

fn data_files(manifest: &str) -> Result<Vec<(MetaKind, String)>> {
    // Tokenize string literals and comments so commented directives and quoted prose are ignored.
    static LEXER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r#"(?s)(?:--)?\[(=*)\[|--[^\r\n]*|'(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*"|[A-Za-z_][A-Za-z_0-9]*|[^\s]"#,
        ).expect("valid manifest token pattern")
    });
    let mut tokens = Vec::new();
    let mut cursor = 0;
    while let Some(capture) = LEXER.captures_at(manifest, cursor) {
        let token = capture.get(0).unwrap();
        cursor = token.end();
        if let Some(level) = capture.get(1) {
            let close = format!("]{}]", level.as_str());
            let end = manifest[cursor..]
                .find(&close)
                .context("Unterminated Lua long bracket")?;
            cursor += end + close.len();
        }
        if !token.as_str().starts_with("--") {
            tokens.push(&manifest[token.start()..cursor]);
        }
    }
    let mut declarations = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if *token != "data_file" {
            continue;
        }
        let mut args = &tokens[index + 1..];
        let function = args.first() == Some(&"(");
        if function {
            args = &args[1..];
        }
        let Some(kind) = args
            .first()
            .and_then(|value| literal(value))
            .and_then(|value| {
                MetaKind::ALL
                    .into_iter()
                    .find(|kind| kind.schema().1 == value)
            })
        else {
            continue;
        };
        let path_index = usize::from(function) + 1;
        let pattern = args
            .get(path_index)
            .and_then(|token| literal(token))
            .context("Expected a literal data_file path")?;
        let pattern = pattern.trim_start_matches("./");
        ensure!(
            !pattern.is_empty()
                && !pattern.contains(['\\', ':'])
                && !pattern.starts_with('/')
                && !pattern.split('/').any(|part| part == ".."),
            "Invalid data_file path {pattern}"
        );
        declarations.push((kind, pattern.into()));
    }
    Ok(declarations)
}

fn literal(token: &str) -> Option<&str> {
    if let Some(rest) = token.strip_prefix('[') {
        let delimiter = rest.find('[')? + 2;
        let body = &token[delimiter..token.len() - delimiter];
        return Some(
            body.strip_prefix("\r\n")
                .or_else(|| body.strip_prefix("\n\r"))
                .or_else(|| body.strip_prefix(['\r', '\n']))
                .unwrap_or(body),
        );
    }
    token
        .strip_prefix('\'')
        .and_then(|token| token.strip_suffix('\''))
        .or_else(|| {
            token
                .strip_prefix('"')
                .and_then(|token| token.strip_suffix('"'))
        })
}
