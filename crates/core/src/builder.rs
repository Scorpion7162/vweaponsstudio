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
}

impl Archetype {
    pub const ALL: [Self; 7] = [
        Self::Pistol,
        Self::Smg,
        Self::Rifle,
        Self::Shotgun,
        Self::Sniper,
        Self::Heavy,
        Self::Melee,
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
        }
    }
}

fn text(tag: &str, value: &str) -> Node {
    let mut node = Node::new(tag);
    node.text = value.to_owned();
    node
}

fn value(tag: &str, value: impl ToString) -> Node {
    let mut node = Node::new(tag);
    node.attributes.push(("value".into(), value.to_string()));
    node
}

fn block(tag: &str, children: Vec<Node>) -> Node {
    let mut node = Node::new(tag);
    node.children = children;
    node
}

impl WeaponPackProject {
    fn add_weapon_slot(&mut self, id: &str) {
        self.metadata.push(MetaFile {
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
        ensure!(
            !self.weapons.iter().enumerate().any(|(index, entry)| {
                Some(index) != skip && hash_name(entry.info.field("Name")) == hash_name(id)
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
        self.check_weapon_id(id, None)?;
        let (group, ammo, sound, clip) = match archetype {
            Archetype::Pistol => ("GROUP_PISTOL", "AMMO_PISTOL", "AUDIO_ITEM_PISTOL", 12),
            Archetype::Smg => ("GROUP_SMG", "AMMO_SMG", "AUDIO_ITEM_SMG", 30),
            Archetype::Rifle => ("GROUP_RIFLE", "AMMO_RIFLE", "AUDIO_ITEM_ASSAULTRIFLE", 30),
            Archetype::Shotgun => ("GROUP_SHOTGUN", "AMMO_SHOTGUN", "AUDIO_ITEM_PUMPSHOTGUN", 8),
            Archetype::Sniper => ("GROUP_SNIPER", "AMMO_SNIPER", "AUDIO_ITEM_SNIPERRIFLE", 5),
            Archetype::Heavy => ("GROUP_MG", "AMMO_MG", "AUDIO_ITEM_COMBATMG", 100),
            Archetype::Melee => ("GROUP_MELEE", "", "", 0),
        };
        let [damage, rpm, range, reload] = archetype.stats();
        let (wheel, aiming) = match archetype {
            Archetype::Pistol => ("WHEEL_PISTOL", "PISTOL_2H_BASE_STRAFE"),
            Archetype::Smg => ("WHEEL_SMG", "RIFLE_LO_BASE_STRAFE"),
            Archetype::Rifle => ("WHEEL_RIFLE", "RIFLE_HI_BASE_STRAFE"),
            Archetype::Shotgun => ("WHEEL_SHOTGUN", "RIFLE_LO_PUMP_STRAFE"),
            Archetype::Sniper => ("WHEEL_SNIPER", "RIFLE_HI_BASE_STRAFE"),
            Archetype::Heavy => ("WHEEL_SMG", "MG_LOW_BASE_STRAFE"),
            Archetype::Melee => ("WHEEL_UNARMED_MELEE", "UNARMED_TARGETING_RESTRAINTS"),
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
        aiming_info.attributes.push(("ref".into(), aiming.into()));
        let mut ammo_info = Node::new("AmmoInfo");
        if !ammo.is_empty() {
            ammo_info.attributes.push(("ref".into(), ammo.into()));
        }
        let mut info = block(
            "Item",
            vec![
                text("Name", id),
                text("Model", model),
                text("Audio", sound),
                text("Slot", &format!("SLOT_{id}")),
                text("DamageType", if clip == 0 { "MELEE" } else { "BULLET" }),
                text("FireType", if clip == 0 { "MELEE" } else { "INSTANT_HIT" }),
                text("WheelSlot", wheel),
                text("Group", group),
                ammo_info,
                aiming_info,
                value("ClipSize", clip),
                value("Damage", damage),
                value("TimeBetweenShots", format!("{:.6}", 60. / rpm)),
                value("ReloadTimeMP", reload),
                value("ReloadTimeSP", reload),
                value("WeaponRange", range),
                value("AccuracySpread", 2.),
                value("RecoilAccuracyMax", 1.5),
                value("RecoilRecoveryRate", 2.),
                value("RecoilShakeAmplitude", 1.),
                text("HumanNameHash", id),
                Node::new("AttachPoints"),
            ],
        );
        info.attributes.push(("type".into(), "CWeaponInfo".into()));
        self.weapons.push(WeaponEntry {
            patch: false,
            template: Some(archetype),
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
            self.metadata.push(MetaFile {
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
        self.weapons.push(copy);
        self.add_weapon_slot(&id);
        Ok(self.weapons.len() - 1)
    }
}
