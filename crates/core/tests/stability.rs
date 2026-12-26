mod common;
use anyhow::Result;
use std::{fs, time::Instant};
use tempfile::tempdir;
use vweapons_core::{Archetype, BuildOptions, ExportProgress, Node, WeaponPackProject};

fn project() -> Result<WeaponPackProject> {
    let mut project = WeaponPackProject::new("QA");
    project.add_base_weapon("WEAPON_QA", Archetype::Pistol, None, "sample", vec![])?;
    Ok(project)
}

#[test]
fn export_summary_reports_missing_assets_before_duplicates() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut p = project()?;
    p.save(root)?;
    let payload = vec![42; 2 * 1024 * 1024 + 1];
    for name in ["a.ydr", "b.ydr", "empty.ytd", "missing.ytd"] {
        p.assets.insert(name.into());
    }
    for name in ["a.ydr", "b.ydr"] {
        fs::write(root.join("assets").join(name), &payload)?;
    }
    fs::write(root.join("assets/empty.ytd"), [])?;
    let summary = p.export_summary(root)?;
    assert_eq!(
        summary.issues,
        [
            "Missing asset missing.ytd",
            "Duplicate content: a.ydr and b.ydr"
        ]
    );
    Ok(())
}

#[test]
fn managed_export_updates_only_owned_files_and_respects_cancellation() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let dest = root.join("pack");
    let mut p = project()?;
    p.save(root)?;
    for name in ["one.ytd", "two.ytd"] {
        fs::write(root.join("assets").join(name), b"same")?;
        p.assets.insert(name.into());
    }
    let summary = p.export_summary(root)?;
    assert_eq!(
        (summary.files, summary.bytes, summary.issues.len()),
        (2, 8, 1)
    );
    let progress = ExportProgress::default();
    p.folder_progress(root, &dest, Default::default(), &progress, false)?;
    let (done, total) = progress.counts();
    assert_eq!(done, total);
    assert!(done > 2);
    let original = fs::read(dest.join("fxmanifest.lua"))?;
    let cancel = ExportProgress::default();
    cancel.cancel();
    let options = BuildOptions {
        spawn_names: true,
        ..Default::default()
    };
    assert!(
        p.folder_progress(root, &dest, options.clone(), &cancel, true)
            .is_err()
    );
    assert_eq!(original, fs::read(dest.join("fxmanifest.lua"))?);
    assert!(!dest.join("spawn-names.txt").exists());
    assert!(
        p.zip_progress(root, &root.join("qa.zip"), Default::default(), &cancel)
            .is_err()
    );
    assert!(!root.join("qa.zip").exists());
    let unchanged = dest.join("stream/one.ytd");
    let stamp = unchanged.metadata()?.modified()?;
    fs::write(root.join("assets/two.ytd"), "changed")?;
    p.folder_progress(root, &dest, options, &Default::default(), true)?;
    assert_eq!(stamp, unchanged.metadata()?.modified()?);
    assert_eq!(fs::read(dest.join("stream/two.ytd"))?, b"changed");
    assert!(dest.join("spawn-names.txt").exists());
    fs::write(dest.join("custom.lua"), "keep")?;
    assert!(
        p.folder_progress(root, &dest, Default::default(), &Default::default(), true)
            .is_err()
    );
    assert_eq!(fs::read(dest.join("custom.lua"))?, b"keep");
    fs::remove_file(dest.join("custom.lua"))?;
    fs::remove_file(&unchanged)?;
    let err = p
        .folder_progress(root, &dest, Default::default(), &Default::default(), true)
        .err()
        .expect("removed file must block update");
    assert!(err.to_string().contains("removed"));
    assert!(!unchanged.exists());
    assert!(dest.join("spawn-names.txt").exists());
    fs::write(&unchanged, "manual")?;
    assert!(
        p.folder_progress(root, &dest, Default::default(), &Default::default(), true)
            .is_err()
    );
    assert_eq!(fs::read(&unchanged)?, b"manual");
    Ok(())
}

#[test]
fn renders_a_textured_legacy_triangle_and_handles_invalid_geometry() -> Result<()> {
    let temp = tempdir()?;
    let mut project = project()?;
    project.save(temp.path())?;
    project.assets.insert("sample.ydr".into());
    common::preview_assets(&temp.path().join("assets"), false)?;
    let mesh = project.mesh(temp.path(), "sample.ydr")?;
    let image = mesh.render(0., 0., 1.)?;
    assert!(
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|c| c[0] > 120 && c[1] == 0)
    );
    assert_ne!(image.pixels, mesh.render(0.5, 0.3, 1.2)?.pixels);
    common::preview_assets(&temp.path().join("assets"), true)?;
    assert!(project.mesh(temp.path(), "sample.ydr").is_err());
    Ok(())
}

#[test]
fn malformed_input_mutations_never_panic() -> Result<()> {
    let tmp = tempdir()?;
    let mut p = project()?;
    p.assets.insert("bad.ydr".into());
    p.save(tmp.path())?;
    let seed = fs::read(tmp.path().join("project.json"))?;
    let xml = p.weapons[0].info.xml()?;
    let mut state = 773u32;
    for i in 0..128 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let mut bytes = seed.clone();
        let offset = state as usize % bytes.len();
        bytes[offset] ^= 0xff;
        fs::write(tmp.path().join("project.json"), &bytes)?;
        let _ = WeaponPackProject::load(tmp.path());
        let _ = Node::parse(&xml[..(state as usize % xml.len())]);
        bytes[..4].copy_from_slice(b"RSC7");
        bytes[4..8].copy_from_slice(&165u32.to_le_bytes());
        bytes[8..12].copy_from_slice(&(1u32 << 27).to_le_bytes());
        bytes[12..16].copy_from_slice(&(1u32 << 27).to_le_bytes());
        fs::write(tmp.path().join("assets/bad.ydr"), &bytes[..16 + i])?;
        assert!(p.mesh(tmp.path(), "bad.ydr").is_err());
    }
    assert!(Node::parse(&format!("{}{}", "<a>".repeat(150), "</a>".repeat(150))).is_err());
    Ok(())
}

#[test]
#[ignore = "large disk benchmark"]
fn benchmark_large_project() -> Result<()> {
    let temp = tempdir()?;
    let mut p = project()?;
    p.save(temp.path())?;
    for i in 0..2000u32 {
        let name = format!("asset_{i}.ytd");
        fs::write(
            temp.path().join("assets").join(&name),
            i.to_le_bytes().repeat(1024),
        )?;
        p.assets.insert(name);
    }
    p.save(temp.path())?;
    let start = Instant::now();
    let loaded = WeaponPackProject::load(temp.path())?;
    let load = start.elapsed();
    let start = Instant::now();
    let summary = loaded.export_summary(temp.path())?;
    assert_eq!(summary.files, 2000);
    let scan = start.elapsed();
    let start = Instant::now();
    loaded.build_zip(
        temp.path(),
        &temp.path().join("large.zip"),
        Default::default(),
    )?;
    println!(
        "2,000 assets: load {load:?}, summary {scan:?}, ZIP {:?}",
        start.elapsed()
    );
    Ok(())
}

#[test]
fn very_large_document_is_rejected_before_reading_its_contents() -> Result<()> {
    let tmp = tempdir()?;
    let path = tmp.path().join("project.json");
    fs::File::create(&path)?.set_len(256 * 1024 * 1024 + 1)?;
    assert!(
        WeaponPackProject::load(tmp.path())
            .unwrap_err()
            .to_string()
            .contains("256 MiB")
    );
    assert!(WeaponPackProject::summary(tmp.path()).is_err());
    assert!(vweapons_core::read_text(path).is_err());
    Ok(())
}

#[test]
fn nested_metadata_cannot_replace_a_project_with_an_unreadable_save() -> Result<()> {
    let tmp = tempdir()?;
    let original = project()?;
    original.save(tmp.path())?;
    let mut edited = original.clone();
    let xml = format!("{}{}", "<a>".repeat(75), "</a>".repeat(75));
    edited.weapons[0].info.children.push(Node::parse(&xml)?);
    let failure = edited.autosave(tmp.path(), 1).unwrap_err();
    assert!(failure.to_string().contains("too deeply nested"));
    assert!(!tmp.path().join(".backups").exists());
    assert_eq!(WeaponPackProject::load(tmp.path())?, original);
    Ok(())
}

#[cfg(windows)]
#[test]
fn locked_files_abort_cleanly_and_can_be_retried() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempdir()?;
    let dir = tmp.path();
    let mut p = project()?;
    p.save(dir)?;
    let manifest = dir.join("project.json");
    let locked = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&manifest)?;
    p.author = "pending".into();
    assert!(p.autosave(dir, 3).is_err());
    drop(locked);
    assert_eq!(WeaponPackProject::load(dir)?.author, "");
    assert!(p.autosave(dir, 3)?);
    assert_eq!(WeaponPackProject::load(dir)?.author, "pending");
    let asset = dir.join("assets/model.ydr");
    fs::write(&asset, b"valid test bytes")?;
    p.assets.insert("model.ydr".into());
    let folder = dir.join("pack");
    let zip = dir.join("pack.zip");
    let locked = fs::File::options().read(true).share_mode(0).open(&asset)?;
    assert!(p.build(dir, &folder, Default::default()).is_err());
    assert!(p.build_zip(dir, &zip, Default::default()).is_err());
    assert!(!folder.exists() && !zip.exists());
    drop(locked);
    p.build(dir, &folder, Default::default())?;
    p.build_zip(dir, &zip, Default::default())?;
    let original = folder.join("stream/model.ydr");
    let locked = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&original)?;
    fs::write(&asset, b"new contents")?;
    assert!(
        p.folder_progress(dir, &folder, Default::default(), &Default::default(), true)
            .is_err()
    );
    drop(locked);
    assert_eq!(fs::read(&original)?, b"valid test bytes");
    p.folder_progress(dir, &folder, Default::default(), &Default::default(), true)?;
    assert_eq!(fs::read(&original)?, b"new contents");
    Ok(())
}

#[test]
fn incomplete_projects_never_publish_partial_exports() -> Result<()> {
    let tmp = tempdir()?;
    let dir = tmp.path();
    let mut p = project()?;
    p.save(dir)?;
    p.assets.extend(["first.ydr".into(), "missing.ytd".into()]);
    fs::write(dir.join("assets/first.ydr"), b"asset")?;
    let folder = dir.join("resource");
    let zip = dir.join("resource.zip");
    for _ in 0..8 {
        assert!(p.build(dir, &folder, Default::default()).is_err());
        assert!(p.build_zip(dir, &zip, Default::default()).is_err());
        assert!(!folder.exists() && !zip.exists());
    }
    let mut names = fs::read_dir(dir)?
        .map(|e| e.map(|item| item.file_name()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    assert_eq!(names, ["Studio.vws", "assets", "project.json"]);
    fs::write(dir.join("assets/missing.ytd"), b"restored")?;
    p.build(dir, &folder, Default::default())?;
    p.build_zip(dir, &zip, Default::default())?;
    assert_eq!(fs::read(folder.join("stream/missing.ytd"))?, b"restored");
    let original = fs::read(&zip)?;
    assert!(p.build_zip(dir, &zip, Default::default()).is_err());
    assert_eq!(fs::read(zip)?, original);
    Ok(())
}

#[test]
fn archived_resource_roundtrip() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let dest = root.join("resource");
    let mut p = project()?;
    p.assets.insert("extra.ytd".into());
    p.save(root)?;
    let asset = root.join("assets/extra.ytd");
    fs::write(&asset, "before")?;
    let progress = Default::default();
    p.folder_progress(root, &dest, Default::default(), &progress, false)?;
    // Equal length and restored timestamps must not conceal changed bytes.
    let modified = fs::metadata(&asset)?.modified()?;
    fs::write(&asset, "after!")?;
    fs::File::options()
        .write(true)
        .open(&asset)?
        .set_modified(modified)?;
    p.folder_progress(root, &dest, Default::default(), &progress, true)?;
    assert_eq!(fs::read(dest.join("stream/extra.ytd"))?, b"after!");
    vweapons_core::rollback_export(root, &dest, &progress)?;
    assert_eq!(fs::read(dest.join("stream/extra.ytd"))?, b"before");
    fs::write(dest.join("stream/extra.ytd"), "manual")?;
    assert!(vweapons_core::rollback_export(root, &dest, &progress).is_err());
    assert_eq!(fs::read(dest.join("stream/extra.ytd"))?, b"manual");
    Ok(())
}

#[test]
fn unchanged_legacy_project_gets_non_destructive_launcher() -> Result<()> {
    let root = tempdir()?;
    let project = project()?;
    project.save(root.path())?;
    let marker = root.path().join("Studio.vws");
    for retain in [0, 3] {
        fs::remove_file(&marker)?;
        assert!(!project.autosave(root.path(), retain)?);
        assert_eq!(fs::read(&marker)?, b"vWeapons Studio 1\n");
        fs::write(&marker, "unrelated")?;
        assert!(!project.autosave(root.path(), retain)?);
        assert_eq!(fs::read(&marker)?, b"unrelated");
    }
    Ok(())
}

#[test]
fn failed_and_unchanged_updates_preserve_last_revision() -> Result<()> {
    let root = tempdir()?;
    let dir = root.path();
    let dest = dir.join("pack");
    let mut p = project()?;
    p.assets.insert("item.ydr".into());
    p.save(dir)?;
    let file = dir.join("assets/item.ydr");
    let progress = Default::default();
    let export = |update| p.folder_progress(dir, &dest, Default::default(), &progress, update);
    fs::write(&file, "one")?;
    export(false)?;
    export(true)?;
    assert!(!dir.join(".export-history").exists());
    fs::write(&file, "two")?;
    export(true)?;
    let history = fs::read_dir(dir.join(".export-history"))?
        .next()
        .unwrap()?
        .path();
    export(true)?;
    fs::remove_file(&file)?;
    assert!(export(true).is_err());
    assert_eq!(fs::read_dir(&history)?.count(), 1);
    // Simulate the extra identical revision left by older builds on a failed update.
    let duplicate = history.join("revision-zzzzzz").join("resource");
    for entry in walkdir::WalkDir::new(&dest) {
        let entry = entry?;
        let target = duplicate.join(entry.path().strip_prefix(&dest)?);
        if entry.file_type().is_dir() {
            fs::create_dir_all(target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    fs::create_dir(dest.join("custom"))?;
    assert!(vweapons_core::rollback_export(dir, &dest, &progress).is_err());
    assert!(dest.join("custom").is_dir());
    fs::remove_dir(dest.join("custom"))?;
    vweapons_core::rollback_export(dir, &dest, &progress)?;
    assert_eq!(fs::read(dest.join("stream/item.ydr"))?, b"one");
    Ok(())
}

#[test]
fn managed_history_is_bounded_and_isolated_from_live_writes() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let dest = root.join("pack");
    let mut p = project()?;
    p.assets.extend(["constant.ytd".into(), "edit.ydr".into()]);
    p.save(root)?;
    fs::write(root.join("assets/constant.ytd"), "unchanged")?;
    for i in 0..8 {
        fs::write(root.join("assets/edit.ydr"), [i])?;
        p.folder_progress(root, &dest, Default::default(), &Default::default(), i > 0)?;
    }
    fs::write(dest.join("stream/constant.ytd"), "modified")?;
    let history = fs::read_dir(root.join(".export-history"))?
        .next()
        .unwrap()?
        .path();
    assert_eq!(fs::read_dir(&history)?.count(), 5);
    for revision in fs::read_dir(history)? {
        assert_eq!(
            fs::read(revision?.path().join("resource/stream/constant.ytd"))?,
            b"unchanged"
        );
    }
    Ok(())
}

#[test]
fn zip_keeps_asset_boundaries_and_aborts_on_missing_input() -> Result<()> {
    use std::io::Read;
    let tmp = tempdir()?;
    let root = tmp.path();
    let mut p = project()?;
    p.save(root)?;
    let files = [
        ("a.ytd", vec![]),
        ("b.ydr", vec![17; 2 * 1024 * 1024]),
        ("c.ytd", vec![42; 4 * 1024 * 1024 + 13]),
        ("d.ytd", vec![7]),
        ("e.ydr", vec![42; 2 * 1024 * 1024 + 1]),
        ("f.ydr", vec![42; 2 * 1024 * 1024 + 1]),
        ("g.ytd", vec![]),
    ];
    for (name, bytes) in &files {
        p.assets.insert((*name).into());
        fs::write(root.join("assets").join(name), bytes)?;
    }
    let path = root.join("pack.zip");
    p.assets.insert("missing.ytd".into());
    assert!(p.build_zip(root, &path, Default::default()).is_err());
    assert!(!path.exists());
    p.assets.remove("missing.ytd");
    p.build_zip(root, &path, Default::default())?;
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    let start = zip.len() - files.len();
    for (index, (name, expected)) in files.into_iter().enumerate() {
        let mut file = zip.by_index(start + index)?;
        assert_eq!(file.name()?, format!("stream/{name}"));
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert!(bytes == expected, "Wrong payload for {name}");
    }
    Ok(())
}
