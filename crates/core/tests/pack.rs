use std::fs;
use tempfile::tempdir;
use vweapons_core::{BuildOptions, MetaFile, MetaKind, Node, WeaponPackProject};

fn weapon(name: &str) -> String {
    format!(
        r#"<CWeaponInfoBlob>
      <SlotNavigateOrder><Item><WeaponSlots><Item><OrderNumber value="300"/><Entry>SLOT_{name}</Entry></Item></WeaponSlots></Item></SlotNavigateOrder>
      <Infos><Item><Infos><Item type="CWeaponInfo"><Name>{name}</Name><Model>demo_model</Model>
      <Damage value="15"/><AttachPoints><Item><AttachBone>WAPClip</AttachBone><Components><Item><Default value="true"/><Name>COMPONENT_DEMO</Name></Item></Components></Item></AttachPoints>
      </Item></Infos></Item></Infos>
    </CWeaponInfoBlob>"#
    )
}

fn import_overlay(root: &std::path::Path, patch_first: bool) -> anyhow::Result<WeaponPackProject> {
    let source = root.join("source");
    fs::create_dir(&source)?;
    let mut declarations = [
        "data_file 'WEAPONINFO_FILE' 'base.meta'",
        "data_file 'WEAPONINFO_FILE_PATCH' 'patch.meta'",
    ];
    if patch_first {
        declarations.reverse();
    }
    fs::write(source.join("fxmanifest.lua"), declarations.join("\n"))?;
    fs::write(source.join("base.meta"), weapon("WEAPON_TEST"))?;
    fs::write(source.join("patch.meta"), weapon("WEAPON_TEST"))?;
    WeaponPackProject::import(&source, &root.join("project"))
}

#[test]
fn checked_autosave_can_reject_unchanged_and_staged_replacements() -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    let temp = tempdir()?;
    let folder = temp.path();
    let project = WeaponPackProject::new("original");
    project.save(folder)?;
    let reject = || anyhow::bail!("external edit");
    assert!(project.autosave_checked(folder, 0, reject).is_err());
    let edit = WeaponPackProject::new("edited");
    assert!(edit.autosave_checked(folder, 0, reject).is_err());
    assert_eq!(WeaponPackProject::load(folder)?, project);

    let external = WeaponPackProject::new("external");
    let result = edit.autosave_checked(folder, 2, || {
        anyhow::ensure!(
            WeaponPackProject::load(folder)? == project,
            "external edit during preparation"
        );
        external.save(folder)
    });
    assert_eq!(
        result.unwrap_err().to_string(),
        "external edit during preparation"
    );
    assert_eq!(WeaponPackProject::load(folder)?, external);
    for changed in [true, false] {
        let saved = edit.autosave_checked(folder, 2, || Ok(()))?;
        let bytes = fs::read(folder.join("project.json"))?;
        assert_eq!(saved, (changed, Sha256::digest(&bytes).into()));
    }
    Ok(())
}

#[test]
fn broken_source_layout_is_rejected_before_load_or_removal() -> anyhow::Result<()> {
    let temp = tempdir()?;
    let mut project = import_overlay(temp.path(), true)?;
    project.metadata.clear();
    let before = project.clone();
    let path = temp.path().join("broken.json");
    fs::write(&path, serde_json::to_vec(&project)?)?;
    assert!(WeaponPackProject::load_manifest(&path).is_err());
    assert!(project.remove_weapon(0).is_err());
    assert_eq!(project, before);
    Ok(())
}

#[test]
fn inventory_and_guide_prefer_the_add_on_in_either_manifest_order() -> anyhow::Result<()> {
    for patch_first in [false, true] {
        let temp = tempdir()?;
        let mut project = import_overlay(temp.path(), patch_first)?;
        let guide = project.build(
            &temp.path().join("project"),
            &temp.path().join("pack"),
            BuildOptions {
                ox_inventory: true,
                ..Default::default()
            },
        )?;
        assert_eq!(
            guide
                .inventory_entries
                .unwrap()
                .matches("['WEAPON_TEST']")
                .count(),
            1
        );
        assert!(guide.instructions.contains("WEAPON_TEST` (add-on)"));
        assert!(!guide.instructions.contains("base override"));
        project.remove_weapon(usize::from(patch_first))?;
        assert!(!project.preview_files()?.contains_key("cl_weaponnames.lua"));
        project.save(&temp.path().join("project"))?;
        assert_eq!(
            WeaponPackProject::load(&temp.path().join("project"))?,
            project
        );
    }
    Ok(())
}

#[test]
fn manifest_honours_lua_long_comment_and_string_levels() -> anyhow::Result<()> {
    let temp = tempdir()?;
    let source = temp.path().join("source");
    fs::create_dir(&source)?;
    fs::write(
        source.join("fxmanifest.lua"),
        r#"
        --[=[ comment containing ]]
        data_file 'WEAPONINFO_FILE' 'missing.meta'
        ]=]
        description [==[ ignored ]=]
        data_file 'WEAPONINFO_FILE' 'also-missing.meta'
        ]==]
        data_file([=[WEAPONINFO_FILE]=], [==[real.meta]==])
    "#,
    )?;
    fs::write(source.join("real.meta"), weapon("WEAPON_REAL"))?;
    let project = WeaponPackProject::import(&source, &temp.path().join("project"))?;
    assert_eq!(project.weapons[0].info.field("Name"), "WEAPON_REAL");
    Ok(())
}

#[test]
fn removing_melee_weapons_prunes_only_their_generated_personalities() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, BaseWeapon};
    let mut project = WeaponPackProject::new("Melee");
    project.add_base_weapon(
        "WEAPON_FIRST",
        Archetype::Melee,
        Some(BaseWeapon::Bat),
        "bat",
        vec![],
    )?;
    project.add_base_weapon(
        "WEAPON_SECOND",
        Archetype::Melee,
        Some(BaseWeapon::Crowbar),
        "crowbar",
        vec![],
    )?;
    let mut patch = project.weapons[0].clone();
    patch.template = None;
    patch.base_weapon = None;
    patch.patch = true;
    project.weapons.push(patch);
    project.remove_weapon(0)?;
    let path = "meta/pedpersonality/pedpersonality.meta";
    assert!(project.compile()?[path].contains("WEAPON_FIRST"));
    project.remove_weapon(1)?;
    let compiled = project.compile()?;
    assert!(!compiled[path].contains("WEAPON_FIRST"));
    assert!(compiled[path].contains("WEAPON_SECOND"));
    project.remove_weapon(0)?;
    assert!(!project.compile()?.contains_key(path));
    Ok(())
}

#[test]
fn duplicate_labels_and_default_preview_match_folder_export() -> anyhow::Result<()> {
    let temp = tempdir()?;
    let mut project = WeaponPackProject::new("Names");
    project.add_preset_weapon(
        "WEAPON_DEMO",
        vweapons_core::Archetype::Pistol,
        "demo",
        vec![],
    )?;
    let copy = project.duplicate_weapon(0)?;
    assert_eq!(
        project.weapons[copy].info.field("HumanNameHash"),
        "WEAPON_DEMO_COPY_1"
    );
    let output = temp.path().join("pack");
    project.build(temp.path(), &output, Default::default())?;
    let preview = project.preview_files()?;
    assert_eq!(
        preview["cl_weaponnames.lua"]
            .matches("AddTextEntry")
            .count(),
        2
    );
    assert!(preview["fxmanifest.lua"].contains("client_script 'cl_weaponnames.lua'"));
    assert!(!preview.contains_key("INSTALL.md"));
    assert!(!project.compile()?.contains_key("cl_weaponnames.lua"));
    for (name, body) in preview {
        assert_eq!(body, fs::read_to_string(output.join(name))?);
    }
    project.weapons[0]
        .info
        .children
        .iter_mut()
        .find(|field| field.tag == "HumanNameHash")
        .unwrap()
        .text = "WT_LOCAL".into();
    let localized = project.duplicate_weapon(0)?;
    assert_eq!(
        project.weapons[localized].info.field("HumanNameHash"),
        "WT_LOCAL"
    );
    Ok(())
}

#[test]
fn rename_repairs_missing_name_without_rewriting_empty_references() -> anyhow::Result<()> {
    let mut project = WeaponPackProject::new("Nameless");
    let xml = weapon("")
        .replace("<Name></Name>", "")
        .replace("<Model>", "<Model key=\"\">");
    project.add_metadata(MetaFile::detect(&xml)?);
    let metadata = project.metadata.clone();
    project.rename_weapon(0, "WEAPON_FIXED")?;
    let info = &project.weapons[0].info;
    assert_eq!(info.field("Name"), "WEAPON_FIXED");
    assert_eq!(info.child("Model").unwrap().attr("key"), Some(""));
    assert_eq!(metadata, project.metadata);
    Ok(())
}

#[test]
fn generic_utility_uses_a_finite_shot_interval() -> anyhow::Result<()> {
    let mut project = WeaponPackProject::new("Utility");
    project.add_preset_weapon(
        "WEAPON_TOOL",
        vweapons_core::Archetype::Utility,
        "tool",
        vec![],
    )?;
    let interval = project.weapons[0]
        .info
        .child("TimeBetweenShots")
        .unwrap()
        .attr("value")
        .unwrap();
    assert!(interval.parse::<f64>()?.is_finite());
    Ok(())
}

#[test]
fn texture_warning_ignores_high_detail_models_regardless_of_case() -> anyhow::Result<()> {
    let temp = tempdir()?;
    let mut project = WeaponPackProject::new("Models");
    project.assets = ["a_HI.ydr", "b+Hi.YDR", "c_hi.ydr", "regular.ydr"]
        .map(String::from)
        .into();
    let warnings = project.validation_warnings(temp.path());
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("regular.ydr"));
    Ok(())
}

#[test]
fn builds_and_edits_template_weapons() -> anyhow::Result<()> {
    let temp = tempdir()?;
    let mut project = WeaponPackProject::new("template-pack");
    project.author = "Test author's pack".into();
    let source = temp.path().join("custom_model.ydr");
    fs::write(&source, b"model fixture")?;
    let folder = temp.path().join("project");
    let model = project.add_asset(&folder, &source)?;
    project.add_preset_weapon(
        "WEAPON_CUSTOM",
        vweapons_core::Archetype::Smg,
        "custom_model",
        vec![model],
    )?;
    let before_organisation = project.compile()?;
    project.weapon_folders.push(vweapons_core::WeaponFolder {
        name: "Longarms".into(),
        patch: false,
        class: None,
    });
    project.weapons[0].sidebar_class = Some(vweapons_core::Archetype::Rifle);
    project.weapons[0].sidebar_folder = Some(0);
    project.save(&folder)?;
    let reopened = WeaponPackProject::load(&folder)?;
    assert_eq!(reopened.weapon_folders, project.weapon_folders);
    assert_eq!(
        reopened.weapons[0].sidebar_class,
        project.weapons[0].sidebar_class
    );
    assert_eq!(reopened.weapons[0].sidebar_folder, Some(0));
    assert_eq!(reopened.compile()?, before_organisation);
    let copy = project.duplicate_weapon(0)?;
    project.rename_weapon(copy, "WEAPON_CUSTOM_ALT")?;
    let compiled = project.compile()?;
    assert!(compiled["meta/weapons/weapons.meta"].contains("SLOT_WEAPON_CUSTOM_ALT"));
    assert!(compiled["meta/weaponarchetypes/weaponarchetypes.meta"].contains("custom_model"));
    assert!(compiled["fxmanifest.lua"].contains("Test author\\'s pack"));
    project.remove_weapon(0)?;
    let output = temp.path().join("resource");
    project.save(&folder)?;
    project.build(&folder, &output, BuildOptions::default())?;
    let imported = WeaponPackProject::import(&output, &temp.path().join("imported"))?;
    assert_eq!(imported.weapons.len(), 1);
    assert_eq!(imported.weapons[0].info.field("Name"), "WEAPON_CUSTOM_ALT");
    assert!(output.join("stream/custom_model.ydr").is_file());
    Ok(())
}

#[test]
fn saves_portable_assets_and_rotates_snapshots() {
    let temp = tempdir().unwrap();
    let folder = temp.path().join("project");
    let source = temp.path().join("demo.ydr");
    fs::write(&source, "model").unwrap();
    let mut project = WeaponPackProject::new("first");
    project.add_asset(&folder, &source).unwrap();
    fs::remove_file(source).unwrap();
    project.save(&folder).unwrap();
    let manifest = folder.join("project.json");
    let saved_at = fs::metadata(&manifest).unwrap().modified().unwrap();
    assert!(!project.autosave(&folder, 0).unwrap());
    assert_eq!(
        fs::metadata(&manifest).unwrap().modified().unwrap(),
        saved_at
    );
    project.name = "second".into();
    assert!(project.autosave(&folder, 2).unwrap());
    project.name = "third".into();
    project.autosave(&folder, 2).unwrap();
    project.name = "fourth".into();
    project.autosave(&folder, 2).unwrap();
    assert!(
        fs::read_to_string(folder.join(".backups/project-1.json"))
            .unwrap()
            .contains("third")
    );
    assert_eq!(WeaponPackProject::load(&folder).unwrap(), project);
    assert_eq!(fs::read(folder.join("assets/demo.ydr")).unwrap(), b"model");
    assert!(
        fs::read_to_string(folder.join(".backups/project-2.json"))
            .unwrap()
            .contains("second")
    );
}

#[test]
fn merges_weapons_and_keyed_animation_sets() {
    let mut project = WeaponPackProject::new("pack");
    for name in ["WEAPON_DEMO_A", "WEAPON_DEMO_B"] {
        project.add_metadata(MetaFile::parse(MetaKind::Weapons, &weapon(name)).unwrap());
        let xml = format!(
            r#"<CWeaponAnimationsSets><WeaponAnimationsSets><Item key="Default"><WeaponAnimations><Item key="{name}"/></WeaponAnimations></Item></WeaponAnimationsSets></CWeaponAnimationsSets>"#
        );
        project.add_metadata(MetaFile::parse(MetaKind::Animations, &xml).unwrap());
    }
    let compiled = project.compile().unwrap();
    assert_eq!(compiled, project.compile().unwrap());
    let weapons = &compiled["meta/weapons/weapons.meta"];
    assert!(weapons.contains("WEAPON_DEMO_A") && weapons.contains("WEAPON_DEMO_B"));
    assert!(weapons.contains("value=\"301\""));
    let anim = Node::parse(&compiled["meta/weaponanimations/weaponanimations.meta"]).unwrap();
    let sets = &anim.child("WeaponAnimationsSets").unwrap().children;
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].child("WeaponAnimations").unwrap().children.len(), 2);
    assert_eq!(compiled["fxmanifest.lua"].matches("data_file").count(), 2);
    assert!(
        compiled["fxmanifest.lua"].contains("data_file 'WEAPONINFO_FILE' 'meta/weapons/*.meta'")
    );
    project.weapons.push(project.weapons[0].clone());
    assert!(project.compile().is_err());
}

#[test]
fn imports_literal_and_glob_declarations_into_editable_project() {
    let temp = tempdir().unwrap();
    let resource = temp.path().join("source");
    fs::create_dir_all(resource.join("meta/components")).unwrap();
    fs::create_dir_all(resource.join("stream")).unwrap();
    fs::write(
        resource.join("fxmanifest.lua"),
        r#"
      -- data_file 'WEAPONINFO_FILE' 'unrelated.meta'
      data_file('WEAPONINFO_FILE', "meta/weapon_demo.meta")
      data_file 'WEAPONCOMPONENTSINFO_FILE' '**/weaponcomponents.meta'
    "#,
    )
    .unwrap();
    fs::write(
        resource.join("meta/weapon_demo.meta"),
        weapon("WEAPON_DEMO"),
    )
    .unwrap();
    fs::write(
        resource.join("meta/components/weaponcomponents.meta"),
        r#"
      <CWeaponComponentInfoBlob><Infos><Item type="CWeaponComponentClipInfo">
      <Name>COMPONENT_DEMO</Name><ClipSize value="20"/><WeaponAttachBone>WAPClip</WeaponAttachBone>
      </Item></Infos></CWeaponComponentInfoBlob>
    "#,
    )
    .unwrap();
    fs::write(resource.join("stream/demo_model.ydr"), "model").unwrap();

    let destination = temp.path().join("project");
    let mut project = WeaponPackProject::import(&resource, &destination).unwrap();
    assert_eq!(project.weapons[0].assets, ["demo_model.ydr"]);
    assert_eq!(
        project.components[0]
            .info
            .child("ClipSize")
            .unwrap()
            .attr("value"),
        Some("20")
    );
    let damage = project.weapons[0]
        .info
        .children
        .iter_mut()
        .find(|node| node.tag == "Damage")
        .unwrap();
    damage.attributes[0].1 = "27".into();
    let output = temp.path().join("built");
    project
        .build(&destination, &output, BuildOptions::default())
        .unwrap();
    assert!(
        fs::read_to_string(output.join("meta/weapons/weapons.meta"))
            .unwrap()
            .contains("value=\"27\"")
    );
    assert!(output.join("stream/demo_model.ydr").exists());
    let zip = temp.path().join("pack.zip");
    project
        .build_zip(&destination, &zip, BuildOptions::default())
        .unwrap();
    let mut archive = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
    assert!(archive.by_name("fxmanifest.lua").is_ok());
    use std::io::Read;
    let mut guide = String::new();
    archive
        .by_name("INSTALL.md")
        .unwrap()
        .read_to_string(&mut guide)
        .unwrap();
    assert!(guide.contains("Extract this ZIP into resources/[weapons]/pack"));
    assert!(guide.contains("ensure pack"));
    assert!(
        fs::read_to_string(output.join("INSTALL.md"))
            .unwrap()
            .contains("ensure built")
    );
    assert!(archive.by_name("ox-weapons.lua").is_err());
}

#[test]
fn replacement_round_trips_aim_offsets_and_patch_manifest() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    fs::create_dir(&source)?;
    let synthetic = source.join("weapon.meta");
    fs::write(
        &synthetic,
        weapon("WEAPON_TEST").replace(
            "</Model>",
            "</Model><FirstPersonScopeOffset x=\"0\" y=\"0.125\" z=\"-0.033\" />",
        ),
    )?;
    let supplied = std::env::var_os("VWEAPONS_REPLACEMENT_TEST").map(std::path::PathBuf::from);
    let folder = temp.path().join("project");
    let mut project =
        WeaponPackProject::import_replacement(supplied.as_deref().unwrap_or(&synthetic), &folder)?;
    let offset = project.weapons[0]
        .info
        .children
        .iter_mut()
        .find(|node| node.tag == "FirstPersonScopeOffset")
        .expect("scope offset");
    offset
        .attributes
        .iter_mut()
        .find(|(axis, _)| axis == "z")
        .unwrap()
        .1 = "-0.044".into();
    project.save(&folder)?;
    let resource = temp.path().join("resource");
    project.build(&folder, &resource, Default::default())?;
    let manifest = fs::read_to_string(resource.join("fxmanifest.lua"))?;
    assert!(manifest.contains("data_file 'WEAPONINFO_FILE_PATCH' 'meta/weapons_patch/*.meta'"));
    let reopened = WeaponPackProject::import(&resource, &temp.path().join("reimport"))?;
    assert!(reopened.weapons[0].patch);
    assert_eq!(
        reopened.weapons[0]
            .info
            .child("FirstPersonScopeOffset")
            .unwrap()
            .attr("z"),
        Some("-0.044")
    );
    assert_eq!(reopened.weapons, project.weapons);
    if supplied.is_some() {
        assert_eq!(fs::read_dir(resource.join("stream"))?.count(), 7);
        assert!(
            reopened.weapons[0]
                .info
                .child("FirstPersonScopeAttachmentData")
                .is_some()
        );
    }
    Ok(())
}

#[test]
fn imports_external_nested_resource() -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let source = if let Some(source) = std::env::var_os("VWEAPONS_RESOURCE_TEST") {
        std::path::PathBuf::from(source)
    } else {
        let source = folder.path().join("resource");
        fs::create_dir_all(source.join("meta/nested/pack"))?;
        fs::create_dir_all(source.join("stream/nested"))?;
        fs::write(
            source.join("fxmanifest.lua"),
            "data_file 'WEAPONINFO_FILE' 'meta/**/**/weapons.meta'\ndata_file 'WEAPONINFO_FILE_PATCH' 'meta/patch.meta'",
        )?;
        fs::write(
            source.join("meta/nested/pack/weapons.meta"),
            weapon("WEAPON_TEST"),
        )?;
        fs::write(source.join("meta/patch.meta"), weapon("WEAPON_TEST"))?;
        fs::write(source.join("stream/nested/demo_model+hi.ytd"), "textures")?;
        source
    };
    let started = std::time::Instant::now();
    let project = WeaponPackProject::import(&source, &folder.path().join("project"))?;
    let import = started.elapsed();
    let project_folder = folder.path().join("project");
    assert_eq!(
        WeaponPackProject::summary(&project_folder)?,
        (project.name.clone(), project.weapons.len())
    );
    if std::env::var_os("VWEAPONS_RESOURCE_TEST").is_some() {
        let mut full = Vec::new();
        let mut summary = Vec::new();
        for _ in 0..7 {
            let now = std::time::Instant::now();
            drop(WeaponPackProject::load(&project_folder)?);
            full.push(now.elapsed());
            let now = std::time::Instant::now();
            drop(WeaponPackProject::summary(&project_folder)?);
            summary.push(now.elapsed());
        }
        full.sort();
        summary.sort();
        eprintln!(
            "Recent project lookup median: full load {:?}, summary {:?}",
            full[3], summary[3]
        );
        let warnings = project.validation_warnings(&project_folder);
        eprintln!(
            "Texture checks: {} confirmed without embedded textures, {} could not be inspected",
            warnings
                .iter()
                .filter(|message| message.contains("or embedded texture dictionary"))
                .count(),
            warnings
                .iter()
                .filter(|message| message.starts_with("Could not check embedded textures"))
                .count()
        );
    }
    let before = fs::metadata(project_folder.join("project.json"))?.len();
    let mut editable = WeaponPackProject::load(&project_folder)?;
    let save_started = std::time::Instant::now();
    for index in 0..12 {
        editable.name = format!("benchmark-{index}");
        editable.autosave(&project_folder, 5)?;
    }
    let save = save_started.elapsed();
    let export_started = std::time::Instant::now();
    assert!(!project.weapons.is_empty());
    let output = folder.path().join("output");
    project.build(
        &folder.path().join("project"),
        &output,
        BuildOptions::default(),
    )?;
    let export = export_started.elapsed();
    let reimport_started = std::time::Instant::now();
    let reopened = WeaponPackProject::import(&output, &folder.path().join("reopened"))?;
    assert_eq!(reopened.weapons, project.weapons);
    assert_eq!(reopened.components, project.components);
    assert_eq!(reopened.assets, project.assets);
    eprintln!(
        "BENCH import_ms={} save_12_ms={} export_ms={} reimport_ms={} manifest_bytes={before}",
        import.as_millis(),
        save.as_millis(),
        export.as_millis(),
        reimport_started.elapsed().as_millis()
    );
    eprintln!(
        "Import, 12 saves, export, and reimport for {} weapons, {} components and {} assets took {:.2?}",
        project.weapons.len(),
        project.components.len(),
        project.assets.len(),
        started.elapsed()
    );
    Ok(())
}

#[test]
fn ball_preset_builds_as_an_add_on_throwable() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, BaseWeapon};
    let mut project = WeaponPackProject::new("Ball test");
    let id = "WEAPON_CUSTOM_BALL";
    project.add_base_weapon(
        id,
        Archetype::Throwable,
        Some(BaseWeapon::Ball),
        "ball_model",
        vec![],
    )?;
    let entry = &project.weapons[0];
    assert!(!entry.patch);
    assert_eq!(entry.info.field("Group"), "GROUP_THROWN");
    assert_eq!(entry.info.field("FireType"), "PROJECTILE");
    assert_eq!(entry.info.field("DamageType"), "NONE");
    let output = project.compile()?;
    assert!(output["meta/weapons/weapons.meta"].contains("ref=\"AMMO_BALL\""));
    assert!(output["meta/weaponanimations/weaponanimations.meta"].contains(id));
    assert!(output["fxmanifest.lua"].contains("WEAPON_ANIMATIONS_FILE"));
    let temp = tempdir()?;
    let destination = temp.path().join("ball_pack");
    let details = project.build(
        temp.path(),
        &destination,
        BuildOptions {
            ox_inventory: true,
            inventory_items: [(
                id.into(),
                vweapons_core::InventoryItem {
                    label: "Lump of Coal".into(),
                    weight: 150,
                },
            )]
            .into(),
            ..BuildOptions::default()
        },
    )?;
    assert_eq!(
        fs::read_to_string(destination.join("cl_weaponnames.lua"))?,
        "AddTextEntry('WEAPON_CUSTOM_BALL', 'Lump of Coal')\n"
    );
    assert!(
        fs::read_to_string(destination.join("fxmanifest.lua"))?
            .contains("client_script 'cl_weaponnames.lua'")
    );
    let entries = fs::read_to_string(destination.join("ox-weapons.lua"))?;
    assert_eq!(details.inventory_entries.as_deref(), Some(entries.as_str()));
    assert!(
        entries
            .contains("label = 'Lump of Coal',\n        weight = 150,\n        throwable = true,")
    );
    assert!(!entries.contains("ammoname"));
    assert!(!entries.contains("return {"));
    assert!(
        details
            .instructions
            .contains("inside the existing Weapons table")
    );
    assert!(details.instructions.contains("ensure ball_pack"));
    Ok(())
}

#[test]
fn named_presets_keep_their_starting_values() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, BaseWeapon};
    let mut project = WeaponPackProject::new("Preset test");
    project.add_base_weapon(
        "WEAPON_CUSTOM50",
        Archetype::Pistol,
        Some(BaseWeapon::Pistol50),
        "demo",
        vec![],
    )?;
    project.add_base_weapon(
        "WEAPON_CUSTOM_BAT",
        Archetype::Melee,
        Some(BaseWeapon::Bat),
        "bat",
        vec![],
    )?;
    assert_eq!(project.weapons[0].inventory_ammo(), Some("ammo-50"));
    assert_eq!(project.weapons[1].inventory_ammo(), None);
    let pistol = &project.weapons[0].info;
    let bat = &project.weapons[1].info;
    assert_eq!(pistol.field("Audio"), "AUDIO_ITEM_PISTOL50");
    assert_eq!(bat.field("FireType"), "MELEE");
    for (weapon, field, expected) in [
        (pistol, "Damage", 51.),
        (pistol, "ClipSize", 9.),
        (pistol, "TimeBetweenShots", 0.52),
        (pistol, "AccuracySpread", 1.),
        (bat, "Damage", 0.),
        (bat, "ForceHitPed", 150.),
        (bat, "NetworkPlayerDamageModifier", 1.),
    ] {
        assert_eq!(
            weapon.child(field).unwrap().attributes[0]
                .1
                .parse::<f64>()?,
            expected,
            "{} {field}",
            weapon.field("Name")
        );
    }
    project.weapons[0]
        .info
        .children
        .iter_mut()
        .find(|field| field.tag == "Audio")
        .unwrap()
        .text = "AUDIO_ITEM_PISTOL".into();
    let temp = tempdir()?;
    let export = project.build(
        temp.path(),
        &temp.path().join("ammo-test"),
        BuildOptions {
            ox_inventory: true,
            ..BuildOptions::default()
        },
    )?;
    assert!(
        export
            .inventory_entries
            .unwrap()
            .contains("ammoname = 'ammo-50'")
    );
    Ok(())
}

#[test]
fn exports_conflicting_component_files_with_ordered_globs() -> anyhow::Result<()> {
    let temp = tempdir()?;
    let source = temp.path().join("source");
    fs::create_dir(&source)?;
    let component = |bone: &str| {
        format!(
            "<CWeaponComponentInfoBlob><Infos><Item type=\"CWeaponComponentInfo\"><Name>COMPONENT_SHARED</Name><WeaponAttachBone>{bone}</WeaponAttachBone></Item></Infos></CWeaponComponentInfoBlob>"
        )
    };
    for (file, bone) in [
        ("a.meta", "WAPClip"),
        ("b.meta", "WAPScop"),
        ("c.meta", "WAPGrip"),
    ] {
        fs::write(source.join(file), component(bone))?;
    }
    fs::write(source.join("weapon.meta"), weapon("WEAPON_DEMO"))?;
    fs::write(
        source.join("fxmanifest.lua"),
        "
data_file 'WEAPONCOMPONENTSINFO_FILE' 'a.meta'
data_file 'WEAPONCOMPONENTSINFO_FILE' 'b.meta'
data_file 'WEAPONINFO_FILE' 'weapon.meta'
data_file 'WEAPONCOMPONENTSINFO_FILE' 'c.meta'
",
    )?;
    let folder = temp.path().join("project");
    let project = WeaponPackProject::import(&source, &folder)?;
    let destination = temp.path().join("export");
    project.build(&folder, &destination, BuildOptions::default())?;
    let manifest = fs::read_to_string(destination.join("fxmanifest.lua"))?;
    assert_eq!(manifest.matches("data_file").count(), 3);
    assert!(
        manifest.contains("data_file 'WEAPONCOMPONENTSINFO_FILE' 'meta/weaponcomponents/*.meta'")
    );
    assert_eq!(
        fs::read_dir(destination.join("meta/weaponcomponents"))?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_file())
            .count(),
        2
    );
    let reimported = WeaponPackProject::import(&destination, &temp.path().join("reimported"))?;
    assert_eq!(reimported.components, project.components);
    assert_eq!(reimported.weapons.len(), 1);
    Ok(())
}

#[test]
fn every_builder_preset_can_be_edited_saved_and_reopened() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, BaseWeapon};
    let temp = tempdir()?;
    let mut project = WeaponPackProject::new("All presets");
    for class in Archetype::ALL {
        let presets = BaseWeapon::for_class(class);
        assert!(!presets.is_empty());
        for &base in presets {
            let index = project.weapons.len();
            let id = format!("WEAPON_QA_{index}");
            project.add_base_weapon(&id, class, Some(base), &format!("fixture_{index}"), vec![])?;
            assert_eq!(project.weapons[index].info.field("Name"), id);
            assert!(project.check_weapon_id(&id, None).is_err());
            let duplicate = project.duplicate_weapon(index)?;
            assert!(project.rename_weapon(duplicate, &id).is_err());
            project.rename_weapon(duplicate, "WEAPON_QA_COPY")?;
            project.remove_weapon(duplicate)?;
        }
    }
    project.save(temp.path())?;
    let loaded = WeaponPackProject::load(temp.path())?;
    assert_eq!(loaded.compile()?, project.compile()?);
    assert_eq!(loaded.weapons.len(), project.weapons.len());
    Ok(())
}

#[test]
fn repeat_import_save_export_and_reopen() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let source = root.join("original.meta");
    fs::write(&source, weapon("WEAPON_TEST"))?;
    let dest = root.join("managed");
    for i in 0..50 {
        let project = root.join(format!("project_{i}"));
        let mut pack = WeaponPackProject::import_replacement(&source, &project)?;
        pack.author = format!("cycle {i}");
        pack.autosave(&project, 2)?;
        let reopened = WeaponPackProject::load(&project)?;
        assert_eq!(pack, reopened);
        reopened.folder_progress(
            &project,
            &dest,
            Default::default(),
            &Default::default(),
            i > 0,
        )?;
        reopened.build_zip(
            &project,
            &root.join(format!("export_{i}.zip")),
            Default::default(),
        )?;
        let reimport = WeaponPackProject::import(&dest, &root.join(format!("roundtrip_{i}")))?;
        assert_eq!(reimport.weapons[0].info, reopened.weapons[0].info);
    }
    Ok(())
}

#[test]
fn legacy_presets_build_in_their_listed_classes() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, BaseWeapon};

    let mut project = WeaponPackProject::new("legacy-presets");
    let mut seen = std::collections::HashSet::new();
    for class in Archetype::ALL {
        for &base in BaseWeapon::for_class(class) {
            assert!(
                seen.insert(base.label()),
                "Duplicate preset: {}",
                base.label()
            );
            let id = format!("WEAPON_PRESET_{}", seen.len());
            project.add_base_weapon(&id, class, Some(base), "custom_model", vec![])?;
            let entry = project.weapons.last().unwrap();
            assert_eq!(entry.base_weapon, Some(base));
            assert_eq!(entry.info.field("Name"), id);
            assert_eq!(entry.info.field("Model"), "custom_model");
            assert_eq!(entry.info.field("Slot"), format!("SLOT_{id}"));
            assert!(base.stats().into_iter().all(f64::is_finite));
        }
    }
    assert_eq!(seen.len(), 115);
    let files = project.compile()?;
    let animations = &files["meta/weaponanimations/weaponanimations.meta"];
    assert!(animations.contains("WEAPON_PRESET_"));
    Ok(())
}

#[test]
fn linked_magazines_export_clip_metadata_and_weapon_references() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, ComponentKind};

    let mut project = WeaponPackProject::new("magazines");
    project.add_preset_weapon("WEAPON_AK74U", Archetype::Rifle, "w_ar_ak74u_smg", vec![])?;
    project.assets.extend(
        [
            "w_ar_ak74u_smg_mag1.ydr",
            "w_ar_ak74u_smg_mag1.ytd",
            "w_ar_ak74u_smg_mag2.ydr",
        ]
        .map(str::to_owned),
    );
    assert!(
        !project
            .compile()?
            .contains_key("meta/weaponcomponents/weaponcomponents.meta")
    );

    let first = project.link_component(0, ComponentKind::Magazine, "w_ar_ak74u_smg_mag1.ydr")?;
    let second = project.link_component(0, ComponentKind::Magazine, "w_ar_ak74u_smg_mag2.ydr")?;
    assert_ne!(first, second);
    assert_eq!(
        project.link_component(0, ComponentKind::Magazine, "w_ar_ak74u_smg_mag1.ydr")?,
        first
    );
    assert_eq!(project.components.len(), 2);
    assert!(
        project.components[0]
            .assets
            .iter()
            .any(|name| name.ends_with("mag1.ytd"))
    );
    assert!(
        project
            .link_component(0, ComponentKind::Magazine, "w_ar_ak74u_smg_mag1.ytd")
            .is_err()
    );

    let reference = &project.weapons[0]
        .info
        .child("AttachPoints")
        .unwrap()
        .children[0];
    assert_eq!(reference.field("AttachBone"), "WAPClip");
    let clips = &reference.child("Components").unwrap().children;
    assert_eq!(clips[0].field("Name"), first);
    assert_eq!(
        clips[0].child("Default").unwrap().attr("value"),
        Some("true")
    );
    assert_eq!(clips[1].field("Name"), second);
    assert_eq!(
        clips[1].child("Default").unwrap().attr("value"),
        Some("false")
    );

    let folder = tempdir()?;
    project.save(folder.path())?;
    let saved = WeaponPackProject::load(folder.path())?;
    let files = saved.compile()?;
    let components = &files["meta/weaponcomponents/weaponcomponents.meta"];
    assert!(components.contains("CWeaponComponentClipInfo"));
    assert!(components.contains("<AttachBone>AAPClip</AttachBone>"));
    assert!(components.contains(&first) && components.contains(&second));
    assert!(files["meta/weapons/weapons.meta"].contains(&first));
    assert!(files["fxmanifest.lua"].contains("data_file 'WEAPONCOMPONENTSINFO_FILE'"));
    Ok(())
}

#[test]
fn component_picker_presets_export_matching_weapon_bones() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, ComponentKind};

    let mut project = WeaponPackProject::new("components");
    project.add_preset_weapon("WEAPON_DEMO", Archetype::Rifle, "demo", vec![])?;
    let mounts = [
        (ComponentKind::Magazine, "WAPClip"),
        (ComponentKind::Scope, "WAPScop"),
        (ComponentKind::SecondaryScope, "WAPScop_2"),
        (ComponentKind::Suppressor, "WAPSupp"),
        (ComponentKind::MuzzleBrake, "WAPSupp"),
        (ComponentKind::Grip, "WAPGrip"),
        (ComponentKind::Flashlight, "WAPFlsh"),
        (ComponentKind::Barrel, "WAPBarrel"),
    ];
    for (index, (kind, bone)) in mounts.into_iter().enumerate() {
        assert!(ComponentKind::ALL.contains(&kind));
        let model = format!("component_{index}.ydr");
        project.assets.insert(model.clone());
        let name = project.link_component(0, kind, &model)?;
        let component = &project.components[index].info;
        assert_eq!(component.field("Name"), name);
        let points = project.weapons[0].info.child("AttachPoints").unwrap();
        let point = points
            .children
            .iter()
            .find(|point| point.field("AttachBone") == bone)
            .unwrap_or_else(|| panic!("Missing {bone} for {kind:?}"));
        let references = &point.child("Components").unwrap().children;
        let reference = references
            .iter()
            .find(|reference| reference.field("Name") == name)
            .unwrap();
        assert_eq!(
            reference.child("Default").unwrap().attr("value"),
            Some(if kind == ComponentKind::Magazine {
                "true"
            } else {
                "false"
            })
        );
    }
    let files = project.compile()?;
    let components = &files["meta/weaponcomponents/weaponcomponents.meta"];
    for schema in [
        "CWeaponComponentClipInfo",
        "CWeaponComponentScopeInfo",
        "CWeaponComponentSuppressorInfo",
        "CWeaponComponentFlashLightInfo",
    ] {
        assert!(components.contains(schema));
    }
    assert_eq!(project.components.len(), ComponentKind::ALL.len());
    Ok(())
}

#[test]
fn changing_default_magazine_clears_other_clip_points() -> anyhow::Result<()> {
    use vweapons_core::{Archetype, ComponentKind, Node};

    let mut project = WeaponPackProject::new("default-magazine");
    project.add_preset_weapon("WEAPON_PDW7", Archetype::Smg, "w_sb_pdw7", vec![])?;
    project.assets.insert("w_sb_pdw7_mag1.ydr".into());
    project.link_component(0, ComponentKind::Magazine, "w_sb_pdw7_mag1.ydr")?;
    let points = project.weapons[0]
        .info
        .children
        .iter_mut()
        .find(|node| node.tag == "AttachPoints")
        .unwrap();
    points.children.push(Node::parse(
        r#"<Item><AttachBone>WAPClip</AttachBone><Components>
        <Item><Name>COMPONENT_PDW7_CLIP_02</Name></Item>
    </Components></Item>"#,
    )?);
    points.children.push(Node::parse(
        r#"<Item><AttachBone>WAPScop</AttachBone><Components>
        <Item><Name>COMPONENT_SCOPE</Name><Default value="true"/></Item>
    </Components></Item>"#,
    )?);

    assert!(project.set_default_magazine(0, 2, 0).is_err());
    project.set_default_magazine(0, 1, 0)?;
    let files = project.compile()?;
    let root = Node::parse(&files["meta/weapons/weapons.meta"])?;
    let weapon = &root.child("Infos").unwrap().children[0]
        .child("Infos")
        .unwrap()
        .children[0];
    let points = &weapon.child("AttachPoints").unwrap().children;
    let default_flags: Vec<_> = points
        .iter()
        .map(|point| {
            point.child("Components").unwrap().children[0]
                .child("Default")
                .unwrap()
                .attr("value")
                .unwrap()
        })
        .collect();
    assert_eq!(default_flags, ["false", "true", "true"]);
    Ok(())
}

#[test]
fn reopening_old_presets_restores_reference_metadata_without_replacing_edits() -> anyhow::Result<()>
{
    use vweapons_core::{Archetype, BaseWeapon, MetaKind};

    let folder = tempdir()?;
    let mut project = WeaponPackProject::new("old-preset");
    let id = "WEAPON_CUSTOM_COMPACT";
    project.add_base_weapon(
        id,
        Archetype::Rifle,
        Some(BaseWeapon::CompactRifle),
        "compact_custom",
        vec![],
    )?;
    let info = &mut project.weapons[0].info;
    info.children.retain(|field| field.tag != "Fx");
    let damage = info
        .children
        .iter_mut()
        .find(|field| field.tag == "Damage")
        .unwrap();
    damage.attributes[0].1 = "42".into();
    project
        .metadata
        .retain(|file| !matches!(file.kind, MetaKind::Animations | MetaKind::Archetypes));
    project.save(folder.path())?;

    let restored = WeaponPackProject::load(folder.path())?;
    let info = &restored.weapons[0].info;
    assert!(info.child("Fx").is_some());
    assert_eq!(info.child("Damage").unwrap().attr("value"), Some("42"));
    let exported = restored.compile()?;
    assert!(exported["meta/weaponanimations/weaponanimations.meta"].contains(id));
    assert!(exported["meta/weaponarchetypes/weaponarchetypes.meta"].contains("compact_custom"));
    Ok(())
}
