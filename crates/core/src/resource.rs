use crate::{ComponentEntry, Node, WeaponEntry, WeaponPackProject, asset_name};
use anyhow::{Context, Result, bail, ensure};
use globset::GlobBuilder;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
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

#[derive(Clone, Copy, Debug, Default)]
pub struct BuildOptions {
    pub spawn_names: bool,
    pub ox_inventory: bool,
}

// Merge keyed containers by identity, and preserve list order at the first occurrence.
fn merge(target: &mut Node, incoming: Node, path: &str) -> Result<()> {
    ensure!(
        target.attributes == incoming.attributes && target.text == incoming.text,
        "Two metadata files define different values for {path}. Review the matching entries before exporting."
    );
    for child in incoming.children {
        let child_path = format!("{path}/{}", child.tag);
        let existing = target.children.iter_mut().find(|node| {
            if node.tag != child.tag {
                return false;
            }
            if node.tag != "Item" {
                return true;
            }
            if let Some(key) = child.attr("key") {
                return node.attr("key") == Some(key);
            }
            if matches!(
                path,
                "/MovementModes"
                    | "/MovementModes/Item/MovementModes"
                    | "/MovementModeUnholsterData"
            ) {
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
        });
        if let Some(existing) = existing {
            merge(existing, child, &child_path)?;
        } else if !target.children.contains(&child) {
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
                {
                    if let Some((_, value)) =
                        order.attributes.iter_mut().find(|(key, _)| key == "value")
                    {
                        let mut number: u32 = value.parse()?;
                        while !used.insert(number) {
                            number = number.checked_add(1).context("Slot order overflow")?;
                        }
                        *value = number.to_string();
                    }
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
    {
        if let Ok(hash) = u32::from_str_radix(value, 16) {
            return hash;
        }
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
impl WeaponPackProject {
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

    pub fn remove_weapon(&mut self, index: usize) -> Result<()> {
        ensure!(
            index < self.weapons.len(),
            "Weapon is no longer in this project"
        );
        if let Some(layout) = &mut self.source_layout {
            ensure!(
                layout
                    .iter()
                    .all(|file| file.weapons.len() == file.weapon_positions.len()),
                "Invalid source weapon positions"
            );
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
        let mut files = String::new();
        let mut declarations = String::new();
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
            let (name, data_type, _) = file.kind.schema();
            let path = format!("meta/{index:04}_{name}");
            files.push_str(&format!("    '{path}',\n"));
            declarations.push_str(&format!("data_file '{data_type}' '{path}'\n"));
            output.insert(path, root.xml()?);
        }
        let mut added = Self::new(&self.name);
        ensure!(
            layout.len() <= self.metadata.len()
                && weapon_end <= self.weapons.len()
                && component_end <= self.components.len(),
            "Invalid imported metadata layout"
        );
        added.metadata = self.metadata[layout.len()..].to_vec();
        added.weapons = self.weapons[weapon_end..].to_vec();
        added.components = self.components[component_end..].to_vec();
        for (path, contents) in added.compile_merged()? {
            if path == "fxmanifest.lua" {
                continue;
            }
            let kind = MetaKind::ALL
                .into_iter()
                .find(|kind| path == format!("meta/{}", kind.schema().0))
                .context("Unknown generated metadata path")?;
            files.push_str(&format!("    '{path}',\n"));
            declarations.push_str(&format!("data_file '{}' '{path}'\n", kind.schema().1));
            output.insert(path, contents);
        }
        output.insert(
            "fxmanifest.lua".into(),
            format!("fx_version 'cerulean'\ngame 'gta5'\n\nfiles {{\n{files}}}\n\n{declarations}"),
        );
        Ok(output)
    }

    fn compile_merged(&self) -> Result<BTreeMap<String, String>> {
        validate_names(self.weapons.iter().map(|entry| &entry.info), "weapon")?;
        validate_names(self.components.iter().map(|entry| &entry.info), "component")?;
        let mut documents = BTreeMap::new();
        for file in &self.metadata {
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
            let mut entries = self
                .weapons
                .iter()
                .filter(|entry| entry.patch == patch)
                .peekable();
            if entries.peek().is_none() {
                continue;
            }
            let root = documents
                .entry(kind)
                .or_insert_with(|| Node::new(kind.schema().2));
            let groups = weapon_groups(root);
            if groups.is_empty() {
                groups.push(Node::new("Item"));
            }
            list(&mut groups[0], "Infos").extend(entries.map(|entry| entry.info.clone()));
        }
        if !self.components.is_empty() {
            let root = documents
                .entry(MetaKind::Components)
                .or_insert_with(|| Node::new(MetaKind::Components.schema().2));
            list(root, "Infos").extend(self.components.iter().map(|entry| entry.info.clone()));
        }
        let mut manifest = "fx_version 'cerulean'\ngame 'gta5'\n\nfiles {\n".to_owned();
        let mut declarations = String::new();
        let mut output = BTreeMap::new();
        for (kind, mut root) in documents {
            if kind == MetaKind::Weapons {
                normalize_slots(&mut root)?;
            }
            let (name, data_type, _) = kind.schema();
            let file = format!("meta/{name}");
            manifest.push_str(&format!("    '{file}',\n"));
            declarations.push_str(&format!("data_file '{data_type}' '{file}'\n"));
            output.insert(file, root.xml()?);
        }
        manifest.push_str("}\n\n");
        manifest.push_str(&declarations);
        output.insert("fxmanifest.lua".into(), manifest);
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
        for asset in &self.assets {
            if let Some((stem, extension)) = asset.rsplit_once('.') {
                if extension.eq_ignore_ascii_case("ydr")
                    && !stem.ends_with("_hi")
                    && !stem.ends_with("+hi")
                    && !texture_stems.contains(&stem.to_ascii_lowercase())
                {
                    if asset_name(asset).is_err() {
                        warnings.push(format!("Invalid model filename {asset}."));
                        continue;
                    }
                    match crate::ydr::has_embedded_textures(&folder.join("assets").join(asset)) {
                        Ok(true) => {}
                        Ok(false) => warnings.push(format!(
                            "The model {asset} has no matching external texture ({stem}.ytd) or embedded texture dictionary."
                        )),
                        Err(error) => warnings.push(format!(
                            "Could not check embedded textures in {asset}: {error}."
                        )),
                    }
                }
            }
        }
        for component in &self.components {
            let bone = component.info.field("WeaponAttachBone");
            if !bone.is_empty()
                && ![
                    "WAPClip",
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
    ) -> Result<()> {
        use std::io::Write;
        ensure!(!destination.exists(), "Build destination already exists");
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let scratch = tempfile::tempdir_in(parent)?;
        let resource = scratch.path().join("resource");
        self.build(project_folder, &resource, options)?;
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        let mut zip = zip::ZipWriter::new(staged.as_file_mut());
        for entry in WalkDir::new(&resource).sort_by_file_name() {
            let entry = entry?;
            if entry.file_type().is_file() {
                let name = entry
                    .path()
                    .strip_prefix(&resource)?
                    .to_string_lossy()
                    .replace('\\', "/");
                zip.start_file(name, zip::write::SimpleFileOptions::default())?;
                std::io::copy(&mut fs::File::open(entry.path())?, &mut zip)?;
            }
        }
        zip.finish()?.flush()?;
        staged.persist_noclobber(destination)?;
        Ok(())
    }

    pub fn build(
        &self,
        project_folder: &Path,
        destination: &Path,
        options: BuildOptions,
    ) -> Result<()> {
        let output = self.compile()?;
        ensure!(!destination.exists(), "Build destination already exists");
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let staged = tempfile::tempdir_in(parent)?;
        fs::create_dir(staged.path().join("meta"))?;
        fs::create_dir(staged.path().join("stream"))?;
        for (path, contents) in output {
            fs::write(staged.path().join(path), contents)?;
        }
        for asset in &self.assets {
            asset_name(asset)?;
            fs::copy(
                project_folder.join("assets").join(asset),
                staged.path().join("stream").join(asset),
            )
            .with_context(|| format!("Copying project asset {asset}"))?;
        }
        if options.spawn_names || options.ox_inventory {
            let mut names = String::new();
            let mut inventory = String::from("return {\n    Weapons = {\n");
            for weapon in &self.weapons {
                let name = weapon.info.field("Name");
                ensure!(
                    name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                    "Invalid spawn name {name}"
                );
                names.push_str(&format!("{name}\n"));
                inventory.push_str(&format!("        ['{name}'] = {{ label = '{name}' }},\n"));
            }
            inventory.push_str("    },\n}\n");
            if options.spawn_names {
                fs::write(staged.path().join("spawn-names.txt"), names)?;
            }
            if options.ox_inventory {
                fs::write(staged.path().join("ox-weapons.lua"), inventory)?;
            }
        }
        fs::rename(staged.path(), destination)?;
        Ok(())
    }

    /// Imports a loose weapon replacement and its adjacent streaming assets.
    pub fn import_replacement(meta: &Path, destination: &Path) -> Result<Self> {
        ensure!(!destination.exists(), "Project destination already exists");
        let source = meta.parent().context("Missing source directory")?;
        let name = meta
            .file_stem()
            .and_then(|name| name.to_str())
            .context("Invalid filename")?;
        let file = MetaFile::parse(MetaKind::WeaponPatch, &fs::read_to_string(meta)?)?;
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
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
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = resource
            .file_name()
            .and_then(|name| name.to_str())
            .context("Missing resource folder name")?;
        let manifest = fs::read_to_string(resource.join("fxmanifest.lua"))?;
        let declarations = data_files(&manifest)?;
        ensure!(
            !declarations.is_empty(),
            "Manifest contains no supported literal weapon metadata declarations"
        );
        let mut project = Self::new(name);
        let staged = tempfile::tempdir_in(parent)?;
        let stream = resource.join("stream");
        if stream.is_dir() {
            ensure!(
                !fs::symlink_metadata(&stream)?.file_type().is_symlink(),
                "Symlinked stream folder"
            );
            let assets = staged.path().join("assets");
            fs::create_dir(&assets)?;
            let mut copied = BTreeMap::<String, String>::new();
            for entry in WalkDir::new(&stream).sort_by_file_name() {
                let entry = entry?;
                let path = entry.path();
                if !entry.file_type().is_file()
                    || !path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("ydr") || ext.eq_ignore_ascii_case("ytd")
                        })
                {
                    continue;
                }
                let name = entry
                    .file_name()
                    .to_str()
                    .context("Expected a UTF-8 asset filename")?;
                asset_name(name)?;
                let destination = assets.join(name);
                if let Some(previous) = copied.get(&name.to_ascii_lowercase()) {
                    ensure!(
                        previous == name && fs::read(&destination)? == fs::read(path)?,
                        "Conflicting asset {name}"
                    );
                } else {
                    fs::copy(path, destination)?;
                    copied.insert(name.to_ascii_lowercase(), name.to_owned());
                    project.assets.insert(name.to_owned());
                }
            }
        }
        let mut candidates = Vec::new();
        for entry in WalkDir::new(resource).min_depth(1).sort_by_file_name() {
            let entry = entry?;
            if entry.file_type().is_file() {
                candidates.push(entry.path().strip_prefix(resource)?.to_owned());
            }
        }
        let asset_index = assets_by_model(&project.assets);
        let mut parsed = BTreeSet::new();
        let mut layout = Vec::new();
        for (kind, pattern) in declarations {
            let glob = GlobBuilder::new(&pattern)
                .literal_separator(true)
                .case_insensitive(true)
                .build()?
                .compile_matcher();
            let mut matched = false;
            for relative in &candidates {
                if glob.is_match(relative) {
                    matched = true;
                    if parsed.insert((kind, relative.to_owned())) {
                        let mut file =
                            MetaFile::parse(kind, &fs::read_to_string(resource.join(relative))?)
                                .with_context(|| format!("Parsing {}", relative.display()))?;
                        layout.push(SourceLayout::capture(
                            &mut file,
                            project.weapons.len(),
                            project.components.len(),
                        ));
                        project.add_indexed_metadata(file, &asset_index);
                    }
                }
            }
            ensure!(
                matched || pattern.contains(['*', '?']),
                "No files match {pattern}"
            );
        }
        ensure!(
            !project.metadata.is_empty(),
            "No weapon metadata files matched the manifest"
        );
        if project.compile_merged().is_err() {
            project.source_layout = Some(layout);
        }
        project.save(staged.path())?;
        fs::rename(staged.path(), destination)?;
        Ok(project)
    }
}

fn data_files(manifest: &str) -> Result<Vec<(MetaKind, String)>> {
    // Tokenize string literals and comments so commented directives and quoted prose are ignored.
    let lexer = regex::Regex::new(
        r#"(?s)--\[\[.*?\]\]|--[^\r\n]*|\[\[.*?\]\]|'(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*"|[A-Za-z_][A-Za-z_0-9]*|[^\s]"#,
    )?;
    let tokens: Vec<_> = lexer
        .find_iter(manifest)
        .map(|token| token.as_str())
        .filter(|token| !token.starts_with("--"))
        .collect();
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
    token
        .strip_prefix('\'')
        .and_then(|token| token.strip_suffix('\''))
        .or_else(|| {
            token
                .strip_prefix('"')
                .and_then(|token| token.strip_suffix('"'))
        })
}
