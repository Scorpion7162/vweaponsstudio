use super::*;
use std::{fs, path::Path};
#[derive(serde::Serialize, serde::Deserialize)]
struct Preset {
    theme: preferences::Theme,
    accent: u32,
    compact: bool,
    pair_textures: bool,
    prefix: String,
    author: String,
    spawn_names: bool,
    ox_inventory: bool,
}
fn report(
    folder: &Path,
    p: &WeaponPackProject,
    others: &[PathBuf],
    inventory: bool,
) -> Result<String> {
    let mut lines = vec![format!("Resource · {}", p.name)];
    lines.extend(p.validation_warnings(folder));
    match p.compile() {
        Ok(files)
            if files
                .get("fxmanifest.lua")
                .is_some_and(|m| m.contains("fx_version") && m.contains("gta5")) =>
        {
            lines.push("Manifest · FiveM GTA V target present".into())
        }
        Ok(_) => lines.push("Missing FiveM manifest or target".into()),
        Err(err) => lines.push(format!("Build error · {err}")),
    }
    if inventory {
        lines.push("Inventory integration · ox_inventory".into());
    }
    let ids = |project: &WeaponPackProject| {
        project
            .weapons
            .iter()
            .map(|w| w.info.field("Name").to_ascii_uppercase())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let current = ids(p);
    for other in others.iter().filter(|path| *path != folder) {
        match WeaponPackProject::load(other) {
            Ok(other) => {
                for id in current.intersection(&ids(&other)) {
                    lines.push(format!("Duplicate · {id} in {}", other.name));
                }
            }
            Err(err) => lines.push(format!("Could not check {} · {err}", other.display())),
        }
    }
    let mut sizes = vec![];
    for name in &p.assets {
        match folder.join("assets").join(name).metadata() {
            Ok(m) if m.is_file() => sizes.push((m.len(), name)),
            _ => lines.push(format!("Missing · {name}")),
        }
    }
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    lines.push(format!(
        "{} assets · {} bytes",
        sizes.len(),
        sizes.iter().map(|v| u128::from(v.0)).sum::<u128>()
    ));
    for (len, name) in sizes {
        lines.push(format!("{len} B · {name}"));
    }
    Ok(lines.join("\n"))
}
fn relocate(folder: &Path, source: &Path, p: &WeaponPackProject) -> Result<usize> {
    let assets = folder.join("assets");
    let mut count = 0;
    for name in &p.assets {
        let dest = assets.join(name);
        let src = source.join(name);
        if dest.try_exists()? || !src.is_file() {
            continue;
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&assets)?;
        std::io::copy(&mut fs::File::open(src)?, &mut tmp)?;
        tmp.persist_noclobber(dest)?;
        count += 1;
    }
    Ok(count)
}
impl Editor {
    pub fn rollback(&mut self) -> Result<()> {
        let folder = self
            .project
            .as_ref()
            .context("Open a project first")?
            .0
            .clone();
        self.pick(
            || {
                let dest = rfd::FileDialog::new()
                    .set_title("Select a managed resource to roll back")
                    .pick_folder()?;
                let message = format!(
                    "Replace {} with the previous export? The current version will be archived.",
                    dest.display()
                );
                let answer = rfd::MessageDialog::new()
                    .set_title("Restore previous export")
                    .set_description(message)
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show();
                (answer == rfd::MessageDialogResult::Yes).then_some(dest)
            },
            move |editor, dest| {
                let progress = std::sync::Arc::new(vweapons_core::ExportProgress::default());
                editor.progress = Some(progress.clone());
                editor.job = Some(Box::new(move || {
                    vweapons_core::rollback_export(&folder, &dest, &progress)?;
                    Ok(JobResult::DialogCompleted(Box::new(|editor| {
                        editor.status = "Previous export restored".into();
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }

    pub fn resource_report(&mut self) -> Result<()> {
        let (folder, p) = self.project.clone().context("Open a project first")?;
        let others = self
            .tools
            .tabs
            .iter()
            .map(|t| t.0.clone())
            .collect::<Vec<_>>();
        let inventory = self.export_options.ox_inventory;
        self.job = Some(Box::new(move || {
            Ok(JobResult::Changes(report(&folder, &p, &others, inventory)?))
        }));
        Ok(())
    }
    pub fn locate_assets(&mut self) -> Result<()> {
        let (folder, p) = self.project.clone().context("Open a project first")?;
        self.pick(
            || {
                rfd::FileDialog::new()
                    .set_title("Find missing files by name in this folder")
                    .pick_folder()
            },
            move |e, source| {
                e.job = Some(Box::new(move || {
                    let count = relocate(&folder, &source, &p)?;
                    Ok(JobResult::DialogCompleted(Box::new(move |e| {
                        e.refresh_pending = true;
                        e.status = format!("Restored {count} missing assets");
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }
    pub fn export_preset(&mut self) -> Result<()> {
        let p = &self.preferences;
        let preset = Preset {
            theme: p.theme,
            accent: p.accent,
            compact: p.compact,
            pair_textures: p.pair_textures,
            prefix: p.prefix.clone(),
            author: p.author.clone(),
            spawn_names: self.export_options.spawn_names,
            ox_inventory: self.export_options.ox_inventory,
        };
        self.pick(
            || {
                rfd::FileDialog::new()
                    .set_file_name("editor-preset.json")
                    .save_file()
            },
            move |e, path| {
                let mut temp =
                    tempfile::NamedTempFile::new_in(path.parent().context("Missing directory")?)?;
                serde_json::to_writer_pretty(&mut temp, &preset)?;
                temp.persist_noclobber(path)?;
                e.status = "Preset saved".into();
                Ok(())
            },
        )
    }
    pub fn import_preset(&mut self) -> Result<()> {
        self.pick(
            || {
                rfd::FileDialog::new()
                    .add_filter("Editor preset", &["json"])
                    .pick_file()
            },
            |e, path| {
                let file = fs::File::open(path)?;
                ensure!(file.metadata()?.len() < 65536, "Preset is too large");
                let preset: Preset = serde_json::from_reader(std::io::BufReader::new(file))?;
                let mut p = e.preferences.clone();
                p.theme = preset.theme;
                p.accent = preset.accent & 0xffffff;
                p.compact = preset.compact;
                p.pair_textures = preset.pair_textures;
                SettingField::Prefix.apply(&mut p, &preset.prefix)?;
                SettingField::Author.apply(&mut p, &preset.author)?;
                e.apply_preferences(p)?;
                e.export_options.spawn_names = preset.spawn_names;
                e.export_options.ox_inventory = preset.ox_inventory;
                e.status = "Preset applied".into();
                Ok(())
            },
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Result, WeaponPackProject, fs, relocate, report};
    #[test]
    fn resource_report_checks_other_tabs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut p = WeaponPackProject::new("First");
        p.add_base_weapon(
            "WEAPON_TEST",
            vweapons_core::Archetype::Pistol,
            None,
            "test",
            vec![],
        )?;
        let other = dir.path().join("second");
        p.save(&other)?;
        let text = report(dir.path(), &p, &[other], true)?;
        assert!(
            text.contains("Duplicate · WEAPON_TEST")
                && text.contains("ox_inventory")
                && text.contains("GTA V target present")
        );
        Ok(())
    }
    #[test]
    fn relocate_missing_only() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut p = WeaponPackProject::new("Example");
        p.assets.insert("example.ytd".into());
        p.save(dir)?;
        assert!(report(dir, &p, &[], true)?.contains("Missing · example.ytd"));
        fs::write(dir.join("example.ytd"), b"one")?;
        assert_eq!(relocate(dir, dir, &p)?, 1);
        fs::write(dir.join("example.ytd"), b"two")?;
        assert_eq!(relocate(dir, dir, &p)?, 0);
        assert_eq!(fs::read(dir.join("assets/example.ytd"))?, b"one");
        assert!(report(dir, &p, &[], false)?.contains("3 B · example.ytd"));
        Ok(())
    }
}

pub type Stamp = Option<(std::time::SystemTime, u64)>;
pub fn stamp(folder: &Path) -> Stamp {
    let m = folder.join("project.json").metadata().ok()?;
    Some((m.modified().ok()?, m.len()))
}
// A stale delayed checkpoint must never become the next recovery candidate.
pub fn protect_checkpoint(
    folder: &Path,
    expected: Stamp,
    project: &WeaponPackProject,
    delayed: bool,
) -> Result<Option<PathBuf>> {
    if check(folder, expected).is_err() {
        return preserve_conflict(folder, project).map(Some);
    }
    if delayed {
        project.save(&folder.join(".recovery"))?;
    }
    Ok(None)
}
fn preserve_conflict(folder: &Path, p: &WeaponPackProject) -> Result<PathBuf> {
    let dir = folder.join(".backups");
    fs::create_dir_all(&dir)?;
    let mut file = tempfile::Builder::new()
        .prefix("conflict-")
        .suffix(".json")
        .tempfile_in(dir)?;
    serde_json::to_writer(&mut file, p)?;
    file.as_file().sync_all()?;
    Ok(file.keep()?.1)
}
pub fn check(folder: &Path, expected: Stamp) -> Result<()> {
    ensure!(
        stamp(folder) == expected,
        "Project changed outside Studio. Save a named snapshot to preserve your edits before reopening."
    );
    Ok(())
}
#[cfg(test)]
mod conflicts {
    #[test]
    fn delayed_conflict_preserves_both_versions_and_existing_recovery() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path();
        let original = super::WeaponPackProject::new("First");
        original.save(path)?;
        let stamp = super::stamp(path);
        assert!(super::protect_checkpoint(path, stamp, &original, true)?.is_none());
        super::WeaponPackProject::new("External edit").save(path)?;
        let local = super::WeaponPackProject::new("Local edit");
        for delayed in [true, false] {
            let backup = super::protect_checkpoint(path, stamp, &local, delayed)?.unwrap();
            assert_eq!(
                super::WeaponPackProject::load_manifest(&backup)?.name,
                "Local edit"
            );
            assert_eq!(super::WeaponPackProject::load(path)?.name, "External edit");
            assert_eq!(
                super::WeaponPackProject::load(&path.join(".recovery"))?.name,
                "First"
            );
        }
        Ok(())
    }
    #[test]
    fn refuses_stale_writes() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path();
        let file = path.join("project.json");
        std::fs::write(&file, "one")?;
        let stamp = super::stamp(path);
        super::check(path, stamp)?;
        std::fs::write(&file, "two entries")?;
        assert!(super::check(path, stamp).is_err());
        let backup = super::preserve_conflict(path, &super::WeaponPackProject::new("Edits"))?;
        assert_eq!(
            super::WeaponPackProject::load_manifest(&backup)?.name,
            "Edits"
        );
        assert_eq!(std::fs::read(&file)?, b"two entries");
        std::fs::remove_file(file)?;
        assert!(super::check(path, stamp).is_err());
        Ok(())
    }
}
