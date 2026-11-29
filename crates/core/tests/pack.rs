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
    assert!(compiled["meta/weapons.meta"].contains("SLOT_WEAPON_CUSTOM_ALT"));
    assert!(compiled["meta/weaponarchetypes.meta"].contains("custom_model"));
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
    project.name = "second".into();
    project.autosave(&folder, 2).unwrap();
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
    let weapons = &compiled["meta/weapons.meta"];
    assert!(weapons.contains("WEAPON_DEMO_A") && weapons.contains("WEAPON_DEMO_B"));
    assert!(weapons.contains("value=\"301\""));
    let anim = Node::parse(&compiled["meta/weaponanimations.meta"]).unwrap();
    let sets = &anim.child("WeaponAnimationsSets").unwrap().children;
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].child("WeaponAnimations").unwrap().children.len(), 2);
    assert_eq!(compiled["fxmanifest.lua"].matches("data_file").count(), 2);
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
        fs::read_to_string(output.join("meta/weapons.meta"))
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
    assert!(manifest.contains("data_file 'WEAPONINFO_FILE_PATCH' 'meta/weapons_patch.meta'"));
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
    }
    if std::env::var_os("VWEAPONS_RESOURCE_TEST").is_some() {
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
