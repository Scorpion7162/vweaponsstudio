use crate::{MetaFile, MetaKind, Node, WeaponEntry, WeaponPackProject, hash_name};
use anyhow::{Result, ensure};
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
}

impl Archetype {
    pub const ALL: [Self; 8] = [
        Self::Pistol,
        Self::Smg,
        Self::Rifle,
        Self::Shotgun,
        Self::Sniper,
        Self::Heavy,
        Self::Melee,
        Self::Throwable,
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
            ],
            Archetype::Smg => &[Self::Smg, Self::MicroSmg, Self::AssaultSmg, Self::MiniSmg],
            Archetype::Rifle => &[
                Self::AssaultRifle,
                Self::CarbineRifle,
                Self::AdvancedRifle,
                Self::SpecialCarbine,
            ],
            Archetype::Shotgun => &[
                Self::PumpShotgun,
                Self::AssaultShotgun,
                Self::SawedOffShotgun,
            ],
            Archetype::Sniper => &[Self::SniperRifle, Self::HeavySniper, Self::MarksmanRifle],
            Archetype::Heavy => &[Self::CombatMg, Self::Mg],
            Archetype::Melee => &[Self::Bat, Self::Crowbar],
            Archetype::Throwable => &[Self::Ball],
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
        }
    }

    fn defaults(self) -> (f64, f64, f64, u16, &'static str, &'static str) {
        match self {
            Self::Pistol => (26.0, 0.37, 120.0, 12, "AUDIO_ITEM_PISTOL", "AMMO_PISTOL"),
            Self::CombatPistol => (
                27.0,
                0.37,
                120.0,
                12,
                "AUDIO_ITEM_COMBATPISTOL",
                "AMMO_PISTOL",
            ),
            Self::Pistol50 => (51.0, 0.52, 120.0, 9, "AUDIO_ITEM_PISTOL50", "AMMO_PISTOL"),
            Self::HeavyPistol => (
                40.0,
                0.42,
                120.0,
                18,
                "AUDIO_ITEM_HEAVYPISTOL",
                "AMMO_PISTOL",
            ),
            Self::AppPistol => (28.0, 0.1, 120.0, 18, "AUDIO_ITEM_APPISTOL", "AMMO_PISTOL"),
            Self::SnsPistol => (28.0, 0.37, 120.0, 6, "AUDIO_ITEM_SNSPISTOL", "AMMO_PISTOL"),
            Self::Revolver => (160.0, 1.833, 120.0, 6, "AUDIO_ITEM_REVOLVER", "AMMO_PISTOL"),
            Self::Smg => (22.0, 0.118, 120.0, 30, "AUDIO_ITEM_SMG", "AMMO_SMG"),
            Self::MicroSmg => (21.0, 0.1, 120.0, 16, "AUDIO_ITEM_MICROSMG", "AMMO_SMG"),
            Self::AssaultSmg => (23.0, 0.13, 120.0, 30, "AUDIO_ITEM_ASSAULTSMG", "AMMO_SMG"),
            Self::MiniSmg => (22.0, 0.118, 120.0, 20, "AUDIO_ITEM_MINISMG", "AMMO_SMG"),
            Self::AssaultRifle => (
                30.0,
                0.158,
                120.0,
                30,
                "AUDIO_ITEM_ASSAULTRIFLE",
                "AMMO_RIFLE",
            ),
            Self::CarbineRifle => (
                32.0,
                0.135,
                120.0,
                30,
                "AUDIO_ITEM_CARBINERIFLE",
                "AMMO_RIFLE",
            ),
            Self::AdvancedRifle => (
                34.0,
                0.12,
                120.0,
                30,
                "AUDIO_ITEM_ADVANCEDRIFLE",
                "AMMO_RIFLE",
            ),
            Self::SpecialCarbine => (
                32.0,
                0.135,
                120.0,
                30,
                "AUDIO_ITEM_CARBINE_SPECIAL",
                "AMMO_RIFLE",
            ),
            Self::PumpShotgun => (29.0, 0.8, 40.0, 8, "AUDIO_ITEM_PUMPSHOTGUN", "AMMO_SHOTGUN"),
            Self::AssaultShotgun => (
                32.0,
                0.3,
                40.0,
                8,
                "AUDIO_ITEM_ASSAULTSHOTGUN",
                "AMMO_SHOTGUN",
            ),
            Self::SawedOffShotgun => (
                40.0,
                1.0,
                40.0,
                8,
                "AUDIO_ITEM_SAWNOFFSHOTGUN",
                "AMMO_SHOTGUN",
            ),
            Self::SniperRifle => (
                101.0,
                1.567,
                1500.0,
                10,
                "AUDIO_ITEM_SNIPERRIFLE",
                "AMMO_SNIPER",
            ),
            Self::HeavySniper => (
                216.0,
                1.2,
                1500.0,
                6,
                "AUDIO_ITEM_HEAVYSNIPER",
                "AMMO_SNIPER",
            ),
            Self::MarksmanRifle => (65.0, 0.3, 1000.0, 8, "AUDIO_ITEM_DMRSNIPER", "AMMO_SNIPER"),
            Self::CombatMg => (32.0, 0.108, 120.0, 100, "AUDIO_ITEM_COMBATMG", "AMMO_MG"),
            Self::Mg => (30.0, 0.137, 120.0, 54, "AUDIO_ITEM_MG", "AMMO_MG"),
            Self::Bat => (0.0, 0.0, 1.6, 0, "", "NULL"),
            Self::Crowbar => (0.0, 0.0, 1.6, 0, "", "NULL"),
            Self::Ball => (0.0, 0.0, 40.0, 1, "", "AMMO_BALL"),
        }
    }

    // Reload (MP/SP), spread, recoil, recovery, shake, headshot, and ped impact.
    fn tuning(self) -> [f64; 8] {
        match self {
            Self::Pistol => [-1.0, -1.0, 1.5, 1.0, 1.0, 1.0, 20.0, 125.0],
            Self::CombatPistol => [-1.0, -1.0, 1.5, 1.0, 1.0, 1.0, 20.0, 125.0],
            Self::Pistol50 => [-1.0, -1.0, 1.0, 1.0, 1.0, 1.5, 18.0, 175.0],
            Self::HeavyPistol => [-1.0, -1.0, 1.4, 1.0, 1.0, 1.0, 20.0, 155.0],
            Self::AppPistol => [-1.0, -1.0, 3.0, 1.0, 1.0, 0.5, 18.0, 100.0],
            Self::SnsPistol => [-1.0, -1.0, 1.75, 1.0, 1.0, 1.0, 20.0, 125.0],
            Self::Revolver => [-1.0, -1.0, 0.2, 1.0, 1.0, 1.5, 18.0, 175.0],
            Self::Smg => [-1.0, -1.0, 3.5, 0.5, 1.0, 0.333, 18.0, 100.0],
            Self::MicroSmg => [-1.0, -1.0, 4.0, 0.5, 1.0, 0.333, 18.0, 120.0],
            Self::AssaultSmg => [-1.0, -1.0, 3.0, 0.5, 1.0, 0.333, 18.0, 120.0],
            Self::MiniSmg => [-1.0, -1.0, 3.5, 0.5, 1.0, 0.333, 18.0, 100.0],
            Self::AssaultRifle => [-1.0, -1.0, 3.5, 0.5, 1.0, 0.333, 18.0, 140.0],
            Self::CarbineRifle => [-1.0, -1.0, 3.0, 0.5, 1.0, 0.333, 18.0, 140.0],
            Self::AdvancedRifle => [-1.0, -1.0, 2.5, 0.5, 1.0, 0.333, 18.0, 100.0],
            Self::SpecialCarbine => [-1.0, -1.0, 3.0, 0.5, 1.0, 0.333, 18.0, 140.0],
            Self::PumpShotgun => [-1.0, -1.0, 2.5, 1.0, 1.0, 2.0, 18.0, 50.0],
            Self::AssaultShotgun => [-1.0, -1.0, 2.5, 1.0, 1.0, 0.666, 18.0, 50.0],
            Self::SawedOffShotgun => [-1.0, -1.0, 2.5, 1.0, 1.0, 2.25, 18.0, 50.0],
            Self::SniperRifle => [-1.0, -1.0, 5.0, 1.0, 1.0, 0.28, 18.0, 170.0],
            Self::HeavySniper => [-1.0, -1.0, 5.0, 1.0, 1.0, 0.28, 18.0, 230.0],
            Self::MarksmanRifle => [-1.0, -1.0, 4.0, 1.0, 1.0, 0.28, 18.0, 170.0],
            Self::CombatMg => [-1.0, -1.0, 5.0, 0.5, 1.0, 0.8, 18.0, 150.0],
            Self::Mg => [-1.0, -1.0, 5.5, 0.5, 1.0, 1.0, 18.0, 150.0],
            Self::Bat => [-1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 18.0, 150.0],
            Self::Crowbar => [-1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 18.0, 115.0],
            Self::Ball => [-1.0, -1.0, 1.0, 1.0, 1.0, 1.0, 18.0, 0.0],
        }
    }

    pub fn stats(self) -> [f64; 4] {
        let (damage, interval, range, ..) = self.defaults();
        [
            damage,
            if interval > 0. { 60. / interval } else { 0. },
            range,
            self.tuning()[0],
        ]
    }
}

fn text(tag: &str, value: &str) -> Node {
    let mut node = Node::new(tag);
    node.text = value.to_owned();
    node
}

fn value(tag: &str, value: impl ToString) -> Node {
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
        if previous == id {
            return Ok(());
        }
        self.check_weapon_id(id, Some(index))?;
        ensure!(
            !self.weapons.iter().enumerate().any(|(other, entry)| {
                other != index && entry.info.field("Name").eq_ignore_ascii_case(&previous)
            }),
            "This imported ID appears in multiple source entries. Rename a unique entry instead."
        );
        fn update(node: &mut Node, previous: &str, next: &str, slot: &str, next_slot: &str) {
            if !previous.is_empty() && node.text.eq_ignore_ascii_case(previous) {
                node.text = next.into();
            } else if node.text.eq_ignore_ascii_case(slot) {
                node.text = next_slot.into();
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
        if let Some(name) = self.weapons[index]
            .info
            .children
            .iter_mut()
            .find(|node| node.tag == "Name")
        {
            name.text = id.into();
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
        let base = if archetype == Archetype::Throwable {
            Some(BaseWeapon::Ball)
        } else {
            base
        };
        ensure!(
            base.is_none_or(|base| BaseWeapon::for_class(archetype).contains(&base)),
            "Base weapon does not match its class"
        );
        self.check_weapon_id(id, None)?;
        let (group, ammo, sound, clip) = match archetype {
            Archetype::Pistol => ("GROUP_PISTOL", "AMMO_PISTOL", "AUDIO_ITEM_PISTOL", 12),
            Archetype::Smg => ("GROUP_SMG", "AMMO_SMG", "AUDIO_ITEM_SMG", 30),
            Archetype::Rifle => ("GROUP_RIFLE", "AMMO_RIFLE", "AUDIO_ITEM_ASSAULTRIFLE", 30),
            Archetype::Shotgun => ("GROUP_SHOTGUN", "AMMO_SHOTGUN", "AUDIO_ITEM_PUMPSHOTGUN", 8),
            Archetype::Sniper => ("GROUP_SNIPER", "AMMO_SNIPER", "AUDIO_ITEM_SNIPERRIFLE", 5),
            Archetype::Heavy => ("GROUP_MG", "AMMO_MG", "AUDIO_ITEM_COMBATMG", 100),
            Archetype::Melee => ("GROUP_MELEE", "", "", 0),
            Archetype::Throwable => ("GROUP_THROWN", "AMMO_BALL", "", 1),
        };
        let [damage, rpm, range, reload] = archetype.stats();
        let (damage, delay, range, clip, sound, ammo) = base.map_or(
            (damage, 60. / rpm, range, clip, sound, ammo),
            BaseWeapon::defaults,
        );
        let [
            reload_mp,
            reload_sp,
            spread,
            recoil,
            recovery,
            shake,
            headshot,
            impact,
        ] = base.map_or(
            [reload, reload, 2., 1.5, 2., 1., 18., 0.],
            BaseWeapon::tuning,
        );
        let thrown = base == Some(BaseWeapon::Ball);
        let (wheel, aiming) = match archetype {
            Archetype::Pistol => ("WHEEL_PISTOL", "PISTOL_2H_BASE_STRAFE"),
            Archetype::Smg => ("WHEEL_SMG", "RIFLE_LO_BASE_STRAFE"),
            Archetype::Rifle => ("WHEEL_RIFLE", "RIFLE_HI_BASE_STRAFE"),
            Archetype::Shotgun => ("WHEEL_SHOTGUN", "RIFLE_LO_PUMP_STRAFE"),
            Archetype::Sniper => ("WHEEL_SNIPER", "RIFLE_HI_BASE_STRAFE"),
            Archetype::Heavy => ("WHEEL_SMG", "MG_LOW_BASE_STRAFE"),
            Archetype::Melee => ("WHEEL_UNARMED_MELEE", "UNARMED_TARGETING_RESTRAINTS"),
            Archetype::Throwable => ("WHEEL_THROWABLE_SPECIAL", "PISTOL_2H_BASE_STRAFE"),
        };
        let texture_dictionary = assets
            .iter()
            .filter_map(|name| {
                let (stem, ext) = name.rsplit_once('.')?;
                ext.eq_ignore_ascii_case("ytd").then_some(stem)
            })
            .min_by_key(|stem| !stem.eq_ignore_ascii_case(model))
            .unwrap_or(model)
            .to_owned();
        let mut aiming_info = Node::new("AimingInfo");
        aiming_info.attributes = vec![("ref".into(), aiming.into())];
        let mut ammo_info = Node::new("AmmoInfo");
        if !ammo.is_empty() {
            ammo_info.attributes = vec![("ref".into(), ammo.into())];
        }
        let mut info = block(
            "Item",
            vec![
                text("Name", id),
                text("Model", model),
                text("Audio", sound),
                text("Slot", &format!("SLOT_{id}")),
                text(
                    "DamageType",
                    if thrown {
                        "NONE"
                    } else if clip == 0 {
                        "MELEE"
                    } else {
                        "BULLET"
                    },
                ),
                text(
                    "FireType",
                    if thrown {
                        "PROJECTILE"
                    } else if clip == 0 {
                        "MELEE"
                    } else {
                        "INSTANT_HIT"
                    },
                ),
                text("WheelSlot", wheel),
                text("Group", group),
                ammo_info,
                aiming_info,
                value("ClipSize", clip),
                value("Damage", damage),
                value("TimeBetweenShots", format!("{delay:.6}")),
                value("ReloadTimeMP", reload_mp),
                value("ReloadTimeSP", reload_sp),
                value("WeaponRange", range),
                value("AccuracySpread", spread),
                value("RecoilAccuracyMax", recoil),
                value("RecoilRecoveryRate", recovery),
                value("RecoilShakeAmplitude", shake),
                text("HumanNameHash", id),
                Node::new("AttachPoints"),
            ],
        );
        info.attributes = vec![("type".into(), "CWeaponInfo".into())];
        if base.is_some() {
            info.children.extend([
                value("HeadShotDamageModifierPlayer", headshot),
                value("ForceHitPed", impact),
            ]);
        }
        if thrown {
            info.children.extend([
                value("ProjectileForce", 10),
                value("Speed", 2000),
                text("WeaponFlags", "CarriedInHand CanFreeAim AnimReload Thrown UsableOnFoot UsableInCover DontSwapWeaponIfNoAmmo NonViolent SuppressGunshotEvent NoWheelStats"),
            ]);
        }
        if matches!(base, Some(BaseWeapon::Bat | BaseWeapon::Crowbar)) {
            let flags = if base == Some(BaseWeapon::Bat) {
                "CarriedInHand AllowMeleeBlock CanLockonOnFoot TwoHanded MeleeClub UsableOnFoot NoWheelStats"
            } else {
                "CarriedInHand AllowMeleeBlock CanLockonOnFoot MeleeClub UsableOnFoot NoWheelStats"
            };
            info.children.extend([
                text("WeaponFlags", flags),
                value("NetworkPlayerDamageModifier", 1),
                value("NetworkPedDamageModifier", 1),
            ]);
        }
        self.add_base_animation(id, base);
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
        if !model.is_empty()
            && !self.metadata.iter().any(|file| {
                file.kind == MetaKind::Archetypes
                    && file.root.child("InitDatas").is_some_and(|items| {
                        items
                            .children
                            .iter()
                            .any(|item| item.field("modelName") == model)
                    })
            })
        {
            self.append_generated(MetaFile {
                kind: MetaKind::Archetypes,
                root: block(
                    "CWeaponModelInfo__InitDataList",
                    vec![block(
                        "InitDatas",
                        vec![block(
                            "Item",
                            vec![
                                text("modelName", model),
                                text("txdName", &texture_dictionary),
                                Node::new("ptfxAssetName"),
                                value("lodDist", 500.),
                            ],
                        )],
                    )],
                ),
            });
        }
        Ok(())
    }

    fn add_base_animation(&mut self, id: &str, base: Option<BaseWeapon>) {
        let clips = match base {
            Some(BaseWeapon::Ball) => vec![
                text("CoverWeaponClipSetHash", "Cover_Wpn_Thrown_Grenade"),
                text("MotionClipSetHash", "Wpn_Grenade_WeaponHolding"),
                text("MotionFilterHash", "BothArms_filter"),
                text("WeaponClipSetHash", "Wpn_Thrown_Grenade"),
                text("WeaponClipSetStreamedHash", "Wpn_Thrown_Grenade_Str"),
            ],
            Some(BaseWeapon::Bat) => vec![
                text("MotionClipSetHash", "weapons@melee_2h"),
                text("WeaponClipSetHash", "melee@holster"),
                text("MeleeClipSetHash", "melee@large_wpn@streamed_core"),
                text(
                    "MeleeVariationClipSetHash",
                    "melee@large_wpn@streamed_variations",
                ),
            ],
            Some(BaseWeapon::Crowbar) => vec![
                text("MotionClipSetHash", "weapons@melee_1h"),
                text("WeaponClipSetHash", "melee@holster"),
                text("MeleeClipSetHash", "melee@small_wpn@streamed_core"),
                text(
                    "MeleeVariationClipSetHash",
                    "melee@small_wpn@streamed_variations",
                ),
            ],
            _ => return,
        };
        let mut animation = block("Item", clips);
        animation.children.push(value("AnimFireRateModifier", 1));
        animation.attributes.push(("key".into(), id.into()));
        let mut default_set = block("Item", vec![block("WeaponAnimations", vec![animation])]);
        default_set
            .attributes
            .push(("key".into(), "Default".into()));
        self.append_generated(MetaFile {
            kind: MetaKind::Animations,
            root: block(
                "CWeaponAnimationsSets",
                vec![block("WeaponAnimationsSets", vec![default_set])],
            ),
        });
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
            if child.tag == "Name" {
                child.text.clone_from(&id);
            }
            if child.tag == "Slot" {
                child.text = format!("SLOT_{id}");
            }
        }
        copy.patch = false;
        self.add_base_animation(&id, copy.base_weapon);
        self.weapons.push(copy);
        self.add_weapon_slot(&id);
        Ok(self.weapons.len() - 1)
    }
}
