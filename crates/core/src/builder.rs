use crate::{MetaFile, MetaKind, Node, WeaponEntry, WeaponPackProject, hash_name};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Archetype {
    Pistol,
    Smg,
    Rifle,
    Shotgun,
    Sniper,
    Heavy,
    Melee,
    Throwable,
    Utility,
}

impl Archetype {
    pub const ALL: [Self; 9] = [
        Self::Pistol,
        Self::Smg,
        Self::Rifle,
        Self::Shotgun,
        Self::Sniper,
        Self::Heavy,
        Self::Melee,
        Self::Throwable,
        Self::Utility,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pistol => "Pistol",
            Self::Smg => "SMG",
            Self::Rifle => "Assault rifle",
            Self::Shotgun => "Shotgun",
            Self::Sniper => "Sniper",
            Self::Heavy => "Heavy",
            Self::Melee => "Melee",
            Self::Throwable => "Throwable",
            Self::Utility => "Utility",
        }
    }

    pub fn stats(self) -> [f64; 4] {
        match self {
            Self::Pistol => [25., 330., 90., 1.6],
            Self::Smg => [21., 750., 120., 2.0],
            Self::Rifle => [32., 650., 220., 2.4],
            Self::Shotgun => [18., 80., 65., 3.0],
            Self::Sniper => [95., 55., 750., 3.0],
            Self::Heavy => [40., 550., 300., 4.5],
            Self::Melee => [25., 75., 2., 0.],
            Self::Throwable => BaseWeapon::Ball.stats(),
            Self::Utility => BaseWeapon::LegacyDigiscanner.stats(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BaseWeapon {
    Pistol,
    CombatPistol,
    Pistol50,
    HeavyPistol,
    AppPistol,
    SnsPistol,
    Revolver,
    Smg,
    MicroSmg,
    AssaultSmg,
    MiniSmg,
    AssaultRifle,
    CarbineRifle,
    AdvancedRifle,
    CompactRifle,
    SpecialCarbine,
    PumpShotgun,
    AssaultShotgun,
    SawedOffShotgun,
    SniperRifle,
    HeavySniper,
    MarksmanRifle,
    CombatMg,
    Mg,
    Bat,
    Crowbar,
    Ball,
    LegacyAcidpackage,
    LegacyAssaultrifleMk2,
    LegacyAutoshotgun,
    LegacyBattleaxe,
    LegacyBattlerifle,
    LegacyBottle,
    LegacyBullpuprifle,
    LegacyBullpuprifleMk2,
    LegacyBullpupshotgun,
    LegacyBzgas,
    LegacyCandycane,
    LegacyCarbinerifleMk2,
    LegacyCeramicpistol,
    LegacyCombatmgMk2,
    LegacyCombatpdw,
    LegacyCombatshotgun,
    LegacyCompactlauncher,
    LegacyDagger,
    LegacyDbshotgun,
    LegacyDigiscanner,
    LegacyDoubleaction,
    LegacyEmplauncher,
    LegacyFertilizercan,
    LegacyFireextinguisher,
    LegacyFirework,
    LegacyFlare,
    LegacyFlaregun,
    LegacyFlashlight,
    LegacyGadgetpistol,
    LegacyGolfclub,
    LegacyGrenade,
    LegacyGrenadelauncher,
    LegacyGrenadelauncherSmoke,
    LegacyGusenberg,
    LegacyHackingdevice,
    LegacyHammer,
    LegacyHatchet,
    LegacyHazardcan,
    LegacyHeavyrifle,
    LegacyHeavyshotgun,
    LegacyHeavysniperMk2,
    LegacyHominglauncher,
    LegacyKnife,
    LegacyKnuckle,
    LegacyMachete,
    LegacyMachinepistol,
    LegacyMarksmanpistol,
    LegacyMarksmanrifleMk2,
    LegacyMetaldetector,
    LegacyMilitaryrifle,
    LegacyMinigun,
    LegacyMolotov,
    LegacyMusket,
    LegacyNavyrevolver,
    LegacyNewspaper,
    LegacyNightstick,
    LegacyPetrolcan,
    LegacyPipebomb,
    LegacyPistolMk2,
    LegacyPistolxm3,
    LegacyPoolcue,
    LegacyPrecisionrifle,
    LegacyProxmine,
    LegacyPumpshotgunMk2,
    LegacyRailgun,
    LegacyRailgunxm3,
    LegacyRaycarbine,
    LegacyRayminigun,
    LegacyRaypistol,
    LegacyRevolverMk2,
    LegacyRpg,
    LegacySmgMk2,
    LegacySmokegrenade,
    LegacySnowball,
    LegacySnowlauncher,
    LegacySnspistolMk2,
    LegacySpecialcarbineMk2,
    LegacyStickybomb,
    LegacyStoneHatchet,
    LegacyStungun,
    LegacyStungunMp,
    LegacyStunrod,
    LegacySwitchblade,
    LegacyTacticalrifle,
    LegacyTecpistol,
    LegacyTranquilizer,
    LegacyVintagepistol,
    LegacyWrench,
}

impl BaseWeapon {
    pub fn for_class(class: Archetype) -> &'static [Self] {
        match class {
            Archetype::Pistol => &[
                Self::Pistol,
                Self::CombatPistol,
                Self::Pistol50,
                Self::HeavyPistol,
                Self::AppPistol,
                Self::SnsPistol,
                Self::Revolver,
                Self::LegacyCeramicpistol,
                Self::LegacyDoubleaction,
                Self::LegacyFlaregun,
                Self::LegacyGadgetpistol,
                Self::LegacyMarksmanpistol,
                Self::LegacyNavyrevolver,
                Self::LegacyPistolMk2,
                Self::LegacyPistolxm3,
                Self::LegacyRaypistol,
                Self::LegacyRevolverMk2,
                Self::LegacySnspistolMk2,
                Self::LegacyStungun,
                Self::LegacyStungunMp,
                Self::LegacyTranquilizer,
                Self::LegacyVintagepistol,
            ],
            Archetype::Smg => &[
                Self::Smg,
                Self::MicroSmg,
                Self::AssaultSmg,
                Self::MiniSmg,
                Self::LegacyCombatpdw,
                Self::LegacyMachinepistol,
                Self::LegacySmgMk2,
                Self::LegacyTecpistol,
            ],
            Archetype::Rifle => &[
                Self::AssaultRifle,
                Self::CarbineRifle,
                Self::AdvancedRifle,
                Self::CompactRifle,
                Self::SpecialCarbine,
                Self::LegacyAssaultrifleMk2,
                Self::LegacyBattlerifle,
                Self::LegacyBullpuprifle,
                Self::LegacyBullpuprifleMk2,
                Self::LegacyCarbinerifleMk2,
                Self::LegacyHeavyrifle,
                Self::LegacyMilitaryrifle,
                Self::LegacySpecialcarbineMk2,
                Self::LegacyTacticalrifle,
            ],
            Archetype::Shotgun => &[
                Self::PumpShotgun,
                Self::AssaultShotgun,
                Self::SawedOffShotgun,
                Self::LegacyAutoshotgun,
                Self::LegacyBullpupshotgun,
                Self::LegacyCombatshotgun,
                Self::LegacyDbshotgun,
                Self::LegacyHeavyshotgun,
                Self::LegacyMusket,
                Self::LegacyPumpshotgunMk2,
            ],
            Archetype::Sniper => &[
                Self::SniperRifle,
                Self::HeavySniper,
                Self::MarksmanRifle,
                Self::LegacyHeavysniperMk2,
                Self::LegacyMarksmanrifleMk2,
                Self::LegacyPrecisionrifle,
            ],
            Archetype::Heavy => &[
                Self::CombatMg,
                Self::Mg,
                Self::LegacyCombatmgMk2,
                Self::LegacyCompactlauncher,
                Self::LegacyEmplauncher,
                Self::LegacyFirework,
                Self::LegacyGrenadelauncher,
                Self::LegacyGrenadelauncherSmoke,
                Self::LegacyGusenberg,
                Self::LegacyHominglauncher,
                Self::LegacyMinigun,
                Self::LegacyRailgun,
                Self::LegacyRailgunxm3,
                Self::LegacyRaycarbine,
                Self::LegacyRayminigun,
                Self::LegacyRpg,
                Self::LegacySnowlauncher,
            ],
            Archetype::Melee => &[
                Self::Bat,
                Self::Crowbar,
                Self::LegacyBattleaxe,
                Self::LegacyBottle,
                Self::LegacyCandycane,
                Self::LegacyDagger,
                Self::LegacyFlashlight,
                Self::LegacyGolfclub,
                Self::LegacyHammer,
                Self::LegacyHatchet,
                Self::LegacyKnife,
                Self::LegacyKnuckle,
                Self::LegacyMachete,
                Self::LegacyNightstick,
                Self::LegacyPoolcue,
                Self::LegacyStoneHatchet,
                Self::LegacyStunrod,
                Self::LegacySwitchblade,
                Self::LegacyWrench,
            ],
            Archetype::Throwable => &[
                Self::Ball,
                Self::LegacyAcidpackage,
                Self::LegacyBzgas,
                Self::LegacyFlare,
                Self::LegacyGrenade,
                Self::LegacyMolotov,
                Self::LegacyNewspaper,
                Self::LegacyPipebomb,
                Self::LegacyProxmine,
                Self::LegacySmokegrenade,
                Self::LegacySnowball,
                Self::LegacyStickybomb,
            ],
            Archetype::Utility => &[
                Self::LegacyDigiscanner,
                Self::LegacyFertilizercan,
                Self::LegacyFireextinguisher,
                Self::LegacyHackingdevice,
                Self::LegacyHazardcan,
                Self::LegacyMetaldetector,
                Self::LegacyPetrolcan,
            ],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pistol => "Pistol",
            Self::CombatPistol => "Combat Pistol",
            Self::Pistol50 => "Pistol .50",
            Self::HeavyPistol => "Heavy Pistol",
            Self::AppPistol => "AP Pistol",
            Self::SnsPistol => "SNS Pistol",
            Self::Revolver => "Heavy Revolver",
            Self::Smg => "SMG",
            Self::MicroSmg => "Micro SMG",
            Self::AssaultSmg => "Assault SMG",
            Self::MiniSmg => "Mini SMG",
            Self::AssaultRifle => "Assault Rifle",
            Self::CarbineRifle => "Carbine Rifle",
            Self::AdvancedRifle => "Advanced Rifle",
            Self::CompactRifle => "Compact Rifle",
            Self::SpecialCarbine => "Special Carbine",
            Self::PumpShotgun => "Pump Shotgun",
            Self::AssaultShotgun => "Assault Shotgun",
            Self::SawedOffShotgun => "Sawed-Off Shotgun",
            Self::SniperRifle => "Sniper Rifle",
            Self::HeavySniper => "Heavy Sniper",
            Self::MarksmanRifle => "Marksman Rifle",
            Self::CombatMg => "Combat MG",
            Self::Mg => "Machine Gun",
            Self::Bat => "Baseball Bat",
            Self::Crowbar => "Crowbar",
            Self::Ball => "Ball",
            Self::LegacyAcidpackage => "Acid Package",
            Self::LegacyAssaultrifleMk2 => "Assault Rifle Mk II",
            Self::LegacyAutoshotgun => "Sweeper Shotgun",
            Self::LegacyBattleaxe => "Battleaxe",
            Self::LegacyBattlerifle => "Battle Rifle",
            Self::LegacyBottle => "Bottle",
            Self::LegacyBullpuprifle => "Bullpup Rifle",
            Self::LegacyBullpuprifleMk2 => "Bullpup Rifle Mk II",
            Self::LegacyBullpupshotgun => "Bullpup Shotgun",
            Self::LegacyBzgas => "BZ Gas",
            Self::LegacyCandycane => "Candy Cane",
            Self::LegacyCarbinerifleMk2 => "Carbine Rifle Mk II",
            Self::LegacyCeramicpistol => "Ceramic Pistol",
            Self::LegacyCombatmgMk2 => "Combat MG Mk II",
            Self::LegacyCombatpdw => "Combat PDW",
            Self::LegacyCombatshotgun => "Combat Shotgun",
            Self::LegacyCompactlauncher => "Compact Grenade Launcher",
            Self::LegacyDagger => "Dagger",
            Self::LegacyDbshotgun => "Double Barrel Shotgun",
            Self::LegacyDigiscanner => "Digiscanner",
            Self::LegacyDoubleaction => "Double-Action Revolver",
            Self::LegacyEmplauncher => "Compact EMP Launcher",
            Self::LegacyFertilizercan => "Fertilizer Can",
            Self::LegacyFireextinguisher => "Fire Extinguisher",
            Self::LegacyFirework => "Firework Launcher",
            Self::LegacyFlare => "Flare",
            Self::LegacyFlaregun => "Flare Gun",
            Self::LegacyFlashlight => "Flashlight",
            Self::LegacyGadgetpistol => "Perico Pistol",
            Self::LegacyGolfclub => "Golf Club",
            Self::LegacyGrenade => "Grenade",
            Self::LegacyGrenadelauncher => "Grenade Launcher",
            Self::LegacyGrenadelauncherSmoke => "Smoke Grenade Launcher",
            Self::LegacyGusenberg => "Gusenberg Sweeper",
            Self::LegacyHackingdevice => "Hacking Device",
            Self::LegacyHammer => "Hammer",
            Self::LegacyHatchet => "Hatchet",
            Self::LegacyHazardcan => "Hazardous Jerry Can",
            Self::LegacyHeavyrifle => "Heavy Rifle",
            Self::LegacyHeavyshotgun => "Heavy Shotgun",
            Self::LegacyHeavysniperMk2 => "Heavy Sniper Mk II",
            Self::LegacyHominglauncher => "Homing Launcher",
            Self::LegacyKnife => "Knife",
            Self::LegacyKnuckle => "Knuckle Dusters",
            Self::LegacyMachete => "Machete",
            Self::LegacyMachinepistol => "Machine Pistol",
            Self::LegacyMarksmanpistol => "Marksman Pistol",
            Self::LegacyMarksmanrifleMk2 => "Marksman Rifle Mk II",
            Self::LegacyMetaldetector => "Metal Detector",
            Self::LegacyMilitaryrifle => "Military Rifle",
            Self::LegacyMinigun => "Minigun",
            Self::LegacyMolotov => "Molotov",
            Self::LegacyMusket => "Musket",
            Self::LegacyNavyrevolver => "Navy Revolver",
            Self::LegacyNewspaper => "Newspaper",
            Self::LegacyNightstick => "Nightstick",
            Self::LegacyPetrolcan => "Jerry Can",
            Self::LegacyPipebomb => "Pipe Bomb",
            Self::LegacyPistolMk2 => "Pistol Mk II",
            Self::LegacyPistolxm3 => "WM 29 Pistol",
            Self::LegacyPoolcue => "Pool Cue",
            Self::LegacyPrecisionrifle => "Precision Rifle",
            Self::LegacyProxmine => "Proximity Mine",
            Self::LegacyPumpshotgunMk2 => "Pump Shotgun Mk II",
            Self::LegacyRailgun => "Railgun",
            Self::LegacyRailgunxm3 => "Railgun (Online)",
            Self::LegacyRaycarbine => "Unholy Hellbringer",
            Self::LegacyRayminigun => "Widowmaker",
            Self::LegacyRaypistol => "Up-n-Atomizer",
            Self::LegacyRevolverMk2 => "Heavy Revolver Mk II",
            Self::LegacyRpg => "RPG",
            Self::LegacySmgMk2 => "SMG Mk II",
            Self::LegacySmokegrenade => "Tear Gas",
            Self::LegacySnowball => "Snowball",
            Self::LegacySnowlauncher => "Snowball Launcher",
            Self::LegacySnspistolMk2 => "SNS Pistol Mk II",
            Self::LegacySpecialcarbineMk2 => "Special Carbine Mk II",
            Self::LegacyStickybomb => "Sticky Bomb",
            Self::LegacyStoneHatchet => "Stone Hatchet",
            Self::LegacyStungun => "Stun Gun",
            Self::LegacyStungunMp => "Stun Gun (Online)",
            Self::LegacyStunrod => "The Shocker",
            Self::LegacySwitchblade => "Switchblade",
            Self::LegacyTacticalrifle => "Service Carbine",
            Self::LegacyTecpistol => "Tactical SMG",
            Self::LegacyTranquilizer => "Tranquilizer",
            Self::LegacyVintagepistol => "Vintage Pistol",
            Self::LegacyWrench => "Wrench",
        }
    }

    fn legacy_profile(self) -> Option<&'static Node> {
        static CATALOG: std::sync::OnceLock<
            std::collections::HashMap<&'static str, &'static Node>,
        > = std::sync::OnceLock::new();
        static DOCUMENT: std::sync::OnceLock<Node> = std::sync::OnceLock::new();
        let catalog = CATALOG.get_or_init(|| {
            DOCUMENT
                .get_or_init(|| {
                    Node::parse(include_str!("legacy_presets.xml"))
                        .expect("Bundled Legacy preset metadata is valid XML")
                })
                .children
                .iter()
                .filter_map(|profile| Some((profile.attr("key")?, profile)))
                .collect()
        });
        catalog.get(format!("{self:?}").as_str()).copied()
    }

    pub(crate) fn legacy_weapon_name(self) -> Option<&'static str> {
        Some(self.legacy_profile()?.child("Item")?.field("Name"))
    }

    pub fn stats(self) -> [f64; 4] {
        let info = self
            .legacy_profile()
            .and_then(|profile| profile.child("Item"))
            .expect("Every base weapon has reference weapon metadata");
        let number = |tag, fallback| {
            info.child(tag)
                .and_then(|field| field.attr("value"))
                .and_then(|value| value.parse::<f64>().ok())
                .unwrap_or(fallback)
        };
        let delay = number("TimeBetweenShots", 0.);
        [
            number("Damage", 0.),
            if delay > 0. { 60. / delay } else { 0. },
            number("WeaponRange", 0.),
            number("AnimReloadRate", 1.),
        ]
    }
}

pub(crate) fn text(tag: &str, value: &str) -> Node {
    let mut node = Node::new(tag);
    node.text = value.to_owned();
    node
}

fn set_text_field(node: &mut Node, tag: &str, replacement: &str) {
    if let Some(field) = node.children.iter_mut().find(|field| field.tag == tag) {
        field.text = replacement.to_owned();
    } else {
        node.children.push(text(tag, replacement));
    }
}

fn fill_missing_fields(target: &mut Node, reference: &Node, omitted: &str) {
    let existing: std::collections::HashSet<_> = target
        .children
        .iter()
        .map(|field| field.tag.as_str())
        .collect();
    let missing: Vec<_> = reference
        .children
        .iter()
        .filter(|field| field.tag != omitted && !existing.contains(field.tag.as_str()))
        .cloned()
        .collect();
    target.children.extend(missing);
}

pub(crate) fn value(tag: &str, value: impl ToString) -> Node {
    let mut node = Node::new(tag);
    node.attributes = vec![("value".into(), value.to_string())];
    node
}

fn block(tag: &str, children: Vec<Node>) -> Node {
    let mut node = Node::new(tag);
    node.children = children.into();
    node
}

impl WeaponPackProject {
    fn append_generated(&mut self, mut file: MetaFile) {
        // Keep imported ranges intact. Only coalesce matching single-branch containers.
        let depth = match file.kind {
            MetaKind::Archetypes => 1,
            MetaKind::Animations | MetaKind::Weapons => 3,
            _ => unreachable!(),
        };
        let imported = self.source_layout.as_ref().map_or(0, Vec::len);
        if let Some(existing) = self
            .metadata
            .iter_mut()
            .skip(imported)
            .rev()
            .find(|f| f.kind == file.kind)
        {
            let mut target = &mut existing.root;
            let mut source = &mut file.root;
            for _ in 0..depth {
                if target.tag != source.tag
                    || target.attributes != source.attributes
                    || target.text != source.text
                    || target.children.len() != 1
                    || source.children.len() != 1
                {
                    self.metadata.push(file);
                    return;
                }
                target = &mut target.children[0];
                source = &mut source.children[0];
            }
            if target.tag == source.tag
                && target.attributes == source.attributes
                && target.text == source.text
                && match file.kind {
                    // The caller has already checked model names.
                    MetaKind::Archetypes => true,
                    MetaKind::Weapons => {
                        let entry = source.children[0].field("Entry");
                        !target
                            .children
                            .iter()
                            .any(|old| old.field("Entry") == entry)
                    }
                    _ => {
                        let key = source.children[0].attr("key");
                        !target.children.iter().any(|old| old.attr("key") == key)
                    }
                }
            {
                target.children.append(&mut source.children);
                return;
            }
        }
        self.metadata.push(file);
    }

    fn add_weapon_slot(&mut self, id: &str) {
        self.append_generated(MetaFile {
            kind: MetaKind::Weapons,
            root: block(
                "CWeaponInfoBlob",
                vec![block(
                    "SlotNavigateOrder",
                    vec![block(
                        "Item",
                        vec![block(
                            "WeaponSlots",
                            vec![block(
                                "Item",
                                vec![
                                    value("OrderNumber", 300),
                                    text("Entry", &format!("SLOT_{id}")),
                                ],
                            )],
                        )],
                    )],
                )],
            ),
        });
    }

    pub fn rename_weapon(&mut self, index: usize, id: &str) -> Result<()> {
        let previous = self
            .weapons
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("Select a weapon"))?
            .info
            .field("Name")
            .to_owned();
        if previous == id && !previous.is_empty() {
            return Ok(());
        }
        self.check_weapon_id(id, Some(index))?;
        if previous.is_empty() {
            set_text_field(&mut self.weapons[index].info, "Name", id);
            return Ok(());
        }
        ensure!(
            !self.weapons.iter().enumerate().any(|(other, entry)| {
                other != index && entry.info.field("Name").eq_ignore_ascii_case(&previous)
            }),
            "This imported ID appears in multiple source entries. Rename a unique entry instead."
        );
        fn update(node: &mut Node, previous: &str, next: &str, slot: &str, next_slot: &str) {
            if node.text.eq_ignore_ascii_case(previous) {
                node.text = next.into();
            } else if node.text.eq_ignore_ascii_case(slot) {
                node.text = next_slot.into();
            }
            for (attribute, value) in &mut node.attributes {
                if attribute == "key" && value.eq_ignore_ascii_case(previous) {
                    *value = next.to_owned();
                }
            }
            for child in &mut node.children {
                update(child, previous, next, slot, next_slot);
            }
        }
        let previous_slot = format!("SLOT_{previous}");
        let next_slot = format!("SLOT_{id}");
        for file in &mut self.metadata {
            update(&mut file.root, &previous, id, &previous_slot, &next_slot);
        }
        for entry in &mut self.weapons {
            update(&mut entry.info, &previous, id, &previous_slot, &next_slot);
        }
        Ok(())
    }

    pub fn check_weapon_id(&self, id: &str, skip: Option<usize>) -> Result<()> {
        ensure!(
            id.starts_with("WEAPON_")
                && id.len() > 7
                && id
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'),
            "Use a unique WEAPON_ ID with uppercase letters, digits, or underscores."
        );
        let id_hash = hash_name(id);
        ensure!(
            !self.weapons.iter().enumerate().any(|(index, entry)| {
                Some(index) != skip && hash_name(entry.info.field("Name")) == id_hash
            }),
            "That weapon ID is already in use."
        );
        Ok(())
    }

    pub fn add_preset_weapon(
        &mut self,
        id: &str,
        archetype: Archetype,
        model: &str,
        assets: Vec<String>,
    ) -> Result<()> {
        self.add_base_weapon(id, archetype, None, model, assets)
    }

    pub fn add_base_weapon(
        &mut self,
        id: &str,
        archetype: Archetype,
        base: Option<BaseWeapon>,
        model: &str,
        assets: Vec<String>,
    ) -> Result<()> {
        let base = match (archetype, base) {
            (Archetype::Throwable, None) => Some(BaseWeapon::Ball),
            (Archetype::Utility, None) => Some(BaseWeapon::LegacyDigiscanner),
            _ => base,
        };
        ensure!(
            base.is_none_or(|base| BaseWeapon::for_class(archetype).contains(&base)),
            "Base weapon does not match its class"
        );
        self.check_weapon_id(id, None)?;
        let reference = base.unwrap_or(BaseWeapon::for_class(archetype)[0]);
        let profile = reference
            .legacy_profile()
            .context("Missing reference weapon metadata")?;
        let mut info = profile
            .child("Item")
            .context("Missing reference weapon definition")?
            .clone();
        if base.is_none() {
            // Generic presets keep their starting stats and empty attachment list.
            let [damage, rpm, range, reload] = archetype.stats();
            let defaults = [
                value("Damage", damage),
                value("TimeBetweenShots", format_args!("{:.6}", 60. / rpm)),
                value("WeaponRange", range),
                value("ReloadTimeMP", reload),
                value("ReloadTimeSP", reload),
                Node::new("AttachPoints"),
            ];
            for field in defaults {
                if let Some(existing) = info.children.iter_mut().find(|node| node.tag == field.tag)
                {
                    *existing = field;
                } else {
                    info.children.push(field);
                }
            }
        }
        for (tag, replacement) in [
            ("Name", id),
            ("Model", model),
            ("HumanNameHash", id),
            ("Slot", &format!("SLOT_{id}")),
        ] {
            set_text_field(&mut info, tag, replacement);
        }
        let texture_dictionary = assets
            .iter()
            .filter_map(|name| {
                let (stem, ext) = name.rsplit_once('.')?;
                ext.eq_ignore_ascii_case("ytd").then_some(stem)
            })
            .min_by_key(|stem| !stem.eq_ignore_ascii_case(model))
            .unwrap_or(model)
            .to_owned();
        self.add_base_animation(id, reference)?;
        self.weapons.push(WeaponEntry {
            patch: false,
            template: Some(archetype),
            base_weapon: base,
            sidebar_class: None,
            sidebar_folder: None,
            info,
            assets,
        });
        self.add_weapon_slot(id);
        self.add_model_archetype(model, &texture_dictionary, profile.child("ModelArchetype"));
        Ok(())
    }

    fn model_names(&self) -> impl Iterator<Item = &str> {
        self.metadata
            .iter()
            .filter(|file| file.kind == MetaKind::Archetypes)
            .filter_map(|file| file.root.child("InitDatas"))
            .flat_map(|items| &items.children)
            .map(|item| item.field("modelName"))
    }

    pub(crate) fn add_model_archetype(
        &mut self,
        model: &str,
        texture_dictionary: &str,
        reference: Option<&Node>,
    ) {
        if !model.is_empty()
            && !self
                .model_names()
                .any(|name| name.eq_ignore_ascii_case(model))
        {
            self.append_model_archetype(model, texture_dictionary, reference);
        }
    }

    fn append_model_archetype(
        &mut self,
        model: &str,
        texture_dictionary: &str,
        reference: Option<&Node>,
    ) {
        let mut item = reference.cloned().unwrap_or_else(|| {
            block(
                "Item",
                vec![text("ptfxAssetName", "null"), value("lodDist", 30)],
            )
        });
        item.tag = "Item".into();
        set_text_field(&mut item, "modelName", model);
        set_text_field(&mut item, "txdName", texture_dictionary);
        self.append_generated(MetaFile {
            kind: MetaKind::Archetypes,
            root: block(
                "CWeaponModelInfo__InitDataList",
                vec![block("InitDatas", vec![item])],
            ),
        });
    }

    pub(crate) fn complete_reference_metadata(&mut self) {
        // Index existing entries so the saved project's animation edits take precedence.
        let mut animations = std::collections::HashMap::new();
        for (file_index, file) in self.metadata.iter().enumerate() {
            if file.kind != MetaKind::Animations {
                continue;
            }
            let Some((sets_index, sets)) = file
                .root
                .children
                .iter()
                .enumerate()
                .find(|(_, node)| node.tag == "WeaponAnimationsSets")
            else {
                continue;
            };
            for (set_index, set) in sets.children.iter().enumerate() {
                let Some(set_key) = set.attr("key") else {
                    continue;
                };
                for (entries_index, entries) in set
                    .children
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| node.tag == "WeaponAnimations")
                {
                    for (entry_index, entry) in entries.children.iter().enumerate() {
                        if let Some(key) = entry.attr("key") {
                            animations
                                .entry((set_key.to_owned(), key.to_ascii_uppercase()))
                                .or_insert((
                                    file_index,
                                    sets_index,
                                    set_index,
                                    entries_index,
                                    entry_index,
                                ));
                        }
                    }
                }
            }
        }
        for weapon in &mut self.weapons {
            let Some(base) = weapon
                .base_weapon
                .or_else(|| weapon.template.map(|class| BaseWeapon::for_class(class)[0]))
            else {
                continue;
            };
            let Some(profile) = base.legacy_profile() else {
                continue;
            };
            let id = weapon.info.field("Name").to_owned();
            if id.is_empty() {
                continue;
            }
            if let Some(stock) = profile.child("Item") {
                fill_missing_fields(&mut weapon.info, stock, "AttachPoints");
            }
            let Some(source_sets) = profile.child("WeaponAnimationsSets") else {
                continue;
            };
            let mut missing = Node::new("WeaponAnimationsSets");
            for set in &source_sets.children {
                let Some(set_key) = set.attr("key") else {
                    continue;
                };
                let Some(source) = set
                    .child("WeaponAnimations")
                    .and_then(|entries| entries.children.first())
                else {
                    continue;
                };
                let key = (set_key.to_owned(), id.to_ascii_uppercase());
                if let Some(&(file, sets, set, entries, entry)) = animations.get(&key) {
                    let target = &mut self.metadata[file].root.children[sets].children[set]
                        .children[entries]
                        .children[entry];
                    fill_missing_fields(target, source, "");
                } else {
                    let mut added_set = set.clone();
                    for animation in &mut added_set.children[0].children {
                        animation.attributes = vec![("key".into(), id.clone())];
                    }
                    missing.children.push(added_set);
                }
            }
            if !missing.children.is_empty() {
                self.metadata.push(MetaFile {
                    kind: MetaKind::Animations,
                    root: block("CWeaponAnimationsSets", vec![missing]),
                });
            }
        }
        let mut known: std::collections::HashSet<_> =
            self.model_names().map(str::to_ascii_lowercase).collect();
        let models: Vec<_> = self
            .weapons
            .iter()
            .filter_map(|weapon| {
                let base = weapon
                    .base_weapon
                    .or_else(|| weapon.template.map(|class| BaseWeapon::for_class(class)[0]))?;
                let model = weapon.info.field("Model");
                Some((model, base.legacy_profile()?.child("ModelArchetype")))
            })
            .chain(
                self.components
                    .iter()
                    .filter(|component| component.info.field("Name").starts_with("COMPONENT_VWS_"))
                    .map(|component| (component.info.field("Model"), None)),
            )
            .filter(|(model, _)| !model.is_empty() && known.insert(model.to_ascii_lowercase()))
            .map(|(model, reference)| (model.to_owned(), reference))
            .collect();
        for (model, reference) in models {
            self.append_model_archetype(&model, &model, reference);
        }
    }

    fn add_base_animation(&mut self, id: &str, base: BaseWeapon) -> Result<()> {
        let mut sets = base
            .legacy_profile()
            .and_then(|profile| profile.child("WeaponAnimationsSets"))
            .context("Missing reference weapon animations")?
            .clone();
        for set in &mut sets.children {
            for entries in &mut set.children {
                for animation in &mut entries.children {
                    animation.attributes = vec![("key".into(), id.into())];
                }
            }
        }
        self.append_generated(MetaFile {
            kind: MetaKind::Animations,
            root: block("CWeaponAnimationsSets", vec![sets]),
        });
        self.metadata.extend(Self::melee_personality(id, base));
        Ok(())
    }

    pub(crate) fn melee_personality(id: &str, base: BaseWeapon) -> Option<MetaFile> {
        let two_handed = match base {
            BaseWeapon::Bat => true,
            BaseWeapon::Crowbar => false,
            _ => return None,
        };
        let hands = if two_handed { "2H" } else { "1H" };
        let unholster = format!("UNHOLSTER_{hands}_MELEE");
        let weapons = || block("Weapons", vec![text("Item", id)]);
        let grip = value("UseLeftHandIk", two_handed);
        let clips = block(
            "Item",
            vec![
                text("MovementClipSetId", "MOVE_ACTION@P_M_ZERO@UNARMED@CORE"),
                text(
                    "WeaponClipSetId",
                    &format!("MOVE_ACTION@GENERIC@{hands}_MELEE_WEAPON@UPPER"),
                ),
                text("WeaponClipFilterId", "UpperbodyAndIk_filter"),
                grip,
                text("UnholsterClipSetId", "MOVE_ACTION@P_M_ZERO@HOLSTER"),
                text("UnholsterClipData", &unholster),
            ],
        );
        let modes = ["DEFAULT_ACTION", "MP_FEMALE_ACTION"].map(|name| {
            block(
                "Item",
                vec![
                    text("Name", name),
                    block(
                        "MovementModes",
                        vec![block(
                            "Item",
                            vec![block(
                                "Item",
                                vec![weapons(), block("ClipSets", vec![clips.clone()])],
                            )],
                        )],
                    ),
                ],
            )
        });
        Some(MetaFile {
            kind: MetaKind::Personality,
            root: block(
                "CPedModelInfo__PersonalityDataList",
                vec![
                    block(
                        "MovementModeUnholsterData",
                        vec![block(
                            "Item",
                            vec![
                                text("Name", "UNHOLSTER_UNARMED"),
                                block(
                                    "UnholsterClips",
                                    vec![block(
                                        "Item",
                                        vec![
                                            weapons(),
                                            text(
                                                "Clip",
                                                &format!(
                                                    "unarmed_holster_{}_melee",
                                                    hands.to_ascii_lowercase()
                                                ),
                                            ),
                                        ],
                                    )],
                                ),
                            ],
                        )],
                    ),
                    block("MovementModes", modes.to_vec()),
                ],
            ),
        })
    }

    pub fn duplicate_weapon(&mut self, index: usize) -> Result<usize> {
        let mut copy = self
            .weapons
            .get(index)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Select a weapon"))?;
        let original = copy.info.field("Name").to_owned();
        let mut sequence = 1;
        let id = loop {
            let candidate = format!("{original}_COPY_{sequence}");
            if self.check_weapon_id(&candidate, None).is_ok() {
                break candidate;
            }
            ensure!(sequence < 10_000, "Could not create a unique weapon ID");
            sequence += 1;
        };
        for child in &mut copy.info.children {
            if child.tag == "Name"
                || (child.tag == "HumanNameHash" && child.text.eq_ignore_ascii_case(&original))
            {
                child.text.clone_from(&id);
            }
            if child.tag == "Slot" {
                child.text = format!("SLOT_{id}");
            }
        }
        copy.patch = false;
        if let Some(base) = copy
            .base_weapon
            .or_else(|| copy.template.map(|class| BaseWeapon::for_class(class)[0]))
        {
            self.add_base_animation(&id, base)?;
        }
        self.weapons.push(copy);
        self.add_weapon_slot(&id);
        Ok(self.weapons.len() - 1)
    }
}
