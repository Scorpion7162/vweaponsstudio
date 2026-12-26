use super::*;
use std::{collections::VecDeque, fs, path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct History {
    current: Option<ProjectSnapshot>,
    pub checkpoint: Option<ProjectSnapshot>,
    pub saved: Option<ProjectSnapshot>,
    past: VecDeque<ProjectSnapshot>,
    future: Vec<ProjectSnapshot>,
}

impl History {
    pub fn available(&self, redo: bool) -> bool {
        if redo {
            !self.future.is_empty()
        } else {
            !self.past.is_empty()
        }
    }
    pub fn record(&mut self, next: &ProjectSnapshot) {
        if self
            .current
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(&next.0, &old.0))
        {
            return;
        }
        if let Some(old) = self.current.replace(next.clone()) {
            if self.past.len() == 30 {
                self.past.pop_front();
            }
            self.past.push_back(old);
            self.future.clear();
        }
    }
    fn step(&mut self, redo: bool) -> Result<ProjectSnapshot> {
        let next = if redo {
            self.future.pop().context("Nothing to redo")?
        } else {
            self.past.pop_back().context("Nothing to undo")?
        };
        if let Some(old) = self.current.replace(next.clone()) {
            if redo {
                self.past.push_back(old);
            } else {
                self.future.push(old);
            }
        }
        Ok(next)
    }
}

fn session() -> Option<PathBuf> {
    recent_file().map(|p| p.with_file_name("session.json"))
}

pub fn recovery() -> Option<PathBuf> {
    let folder: PathBuf =
        serde_json::from_slice(&vweapons_core::read_document(&session()?).ok()?).ok()?;
    folder.join("project.json").is_file().then_some(folder)
}

pub fn remember(folder: &Path) -> Result<()> {
    use std::io::Write;
    if let Some(path) = session() {
        let dir = path.parent().context("Missing session directory")?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(&folder.canonicalize()?)?)?;
        tmp.persist(path)?;
    }
    Ok(())
}

pub fn clear_session(folder: &Path) {
    if let Some(path) = session()
        && recovery().as_ref() == folder.canonicalize().ok().as_ref()
    {
        let _ = fs::remove_file(path);
    }
}

impl Editor {
    pub fn before_switch(&mut self) -> Result<()> {
        ensure!(
            !self.busy && self.job.is_none(),
            "Wait for the current operation"
        );
        ensure!(
            self.weapon_draft.is_none(),
            "Finish or cancel the draft before switching projects"
        );
        self.commit_input()?;
        if self.save_pending {
            self.save_immediately = true;
            anyhow::bail!("Saving changes. Retry after the save completes.");
        }
        Ok(())
    }
    pub fn undo(&mut self, redo: bool) -> Result<()> {
        ensure!(!self.transferring, "Wait for the current operation");
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        self.history.record(project);
        *project = self.history.step(redo)?;
        self.reset_after_history();
        Ok(())
    }
    pub fn reset_after_history(&mut self) {
        if let Some((_, project)) = &self.project {
            if project.weapons.is_empty() || project.components.is_empty() {
                self.selection.components = project.weapons.is_empty();
            }
            let count = if self.selection.components {
                project.components.len()
            } else {
                project.weapons.len()
            };
            self.selection.selected = self.selection.selected.min(count.saturating_sub(1));
        }
        self.selection.selected_entries.clear();
        self.input = None;
        self.preview = None;

        self.dialogs.attachment_picker = None;
        self.dialogs.component_picker = None;
        self.textures.texture_asset = None;
        self.visual = None;
        self.dialogs.drawer = None;
        self.render_cache.clear();
        self.save_pending = true;
        self.refresh_pending = true;
        self.status = "Saving changes…".into();
    }
    pub fn restore_backup(&mut self) -> Result<()> {
        self.before_switch()?;
        let folder = self
            .project
            .as_ref()
            .context("Open a project first")?
            .0
            .clone();
        let backups = folder.join(".backups");
        self.pick(
            move || {
                rfd::FileDialog::new()
                    .set_directory(backups)
                    .set_title("Restore project metadata")
                    .add_filter("Project backup", &["json"])
                    .pick_file()
            },
            move |editor, path| {
                editor.job = Some(Box::new(move || {
                    let p = WeaponPackProject::load_manifest(&path)?;
                    p.compile()?;
                    Ok(JobResult::Restore(ProjectSnapshot(Arc::new(p))))
                }));
                Ok(())
            },
        )
    }
    pub fn snapshot_file(&mut self) -> Result<()> {
        let (root, project) = self.project.as_ref().context("Open a project first")?;
        let backups = root.join(".backups");
        let project = project.clone();
        self.pick(
            move || {
                rfd::FileDialog::new()
                    .set_directory(backups)
                    .set_title("Save metadata snapshot")
                    .add_filter("Snapshot", &["json"])
                    .save_file()
            },
            move |e, path| {
                e.job = Some(Box::new(move || {
                    let mut temp = tempfile::NamedTempFile::new_in(
                        path.parent().context("Invalid destination")?,
                    )?;
                    serde_json::to_writer(&mut temp, &*project)?;
                    temp.persist_noclobber(&path)
                        .context("Choose a new snapshot filename")?;
                    Ok(JobResult::DialogCompleted(Box::new(|e| {
                        e.status = "Snapshot saved".into();
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }
    pub fn compare_file(&mut self) -> Result<()> {
        let (_, project) = self.project.as_ref().context("Open a project first")?;
        let project = project.clone();
        self.pick(
            || {
                rfd::FileDialog::new()
                    .set_title("Compare project or snapshot")
                    .add_filter("Project metadata", &["json"])
                    .pick_file()
            },
            move |e, path| {
                e.job = Some(Box::new(move || {
                    let old = WeaponPackProject::load_manifest(&path)?;
                    changes(&old, &project, "No metadata differences.")
                }));
                Ok(())
            },
        )
    }
    pub fn compare(&mut self) -> Result<()> {
        let (_, project) = self.project.as_ref().context("Open a project first")?;
        let baseline = self.history.saved.clone().context("No saved revision")?;
        let project = project.clone();
        self.job = Some(Box::new(move || {
            changes(
                &baseline,
                &project,
                "No metadata changes since the last save.",
            )
        }));
        Ok(())
    }
}

fn changes(
    before: &WeaponPackProject,
    after: &WeaponPackProject,
    empty: &str,
) -> Result<JobResult> {
    let mut lines = Vec::new();
    diff(
        "",
        &serde_json::to_value(before)?,
        &serde_json::to_value(after)?,
        &mut lines,
    );
    if lines.is_empty() {
        lines.push(empty.into());
    }
    Ok(JobResult::Changes(lines.join("\n")))
}

fn diff(path: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
    const LIMIT: usize = 500;
    if a == b {
        return;
    }
    match (a, b) {
        (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
            for key in x
                .keys()
                .chain(y.keys())
                .collect::<std::collections::BTreeSet<_>>()
            {
                diff(&format!("{path}/{key}"), &a[key], &b[key], out);
                if out.len() > LIMIT {
                    break;
                }
            }
        }
        (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
            for i in 0..x.len().max(y.len()) {
                diff(&format!("{path}/{i}"), &a[i], &b[i], out);
                if out.len() > LIMIT {
                    break;
                }
            }
        }
        _ if out.len() == LIMIT => out.push("More changes omitted".into()),
        _ => out.push(format!(
            "{path}   {} → {}",
            a.to_string().chars().take(160).collect::<String>(),
            b.to_string().chars().take(160).collect::<String>()
        )),
    }
}

fn rename_component(
    project: &mut WeaponPackProject,
    index: usize,
    field: usize,
    id: &str,
) -> Result<Vec<usize>> {
    use vweapons_core::hash_name;
    let mut linked = Vec::new();

    let name = &project.components[index].info.children[field].text;
    if name == id {
        return Ok(linked);
    }
    ensure!(
        !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
        "Use a component ID with letters, digits, or underscores."
    );
    let previous = hash_name(name);
    let next = hash_name(id);
    for (other, entry) in project.components.iter().enumerate() {
        if other != index {
            let hash = hash_name(entry.info.field("Name"));
            ensure!(
                hash != previous,
                "This component ID has multiple definitions."
            );
            ensure!(hash != next, "That component ID is already in use.");
        }
    }
    if !name.is_empty() {
        for (index, weapon) in project.weapons.iter_mut().enumerate() {
            let Some(root) = weapon
                .info
                .children
                .iter()
                .position(|n| n.tag == "AttachPoints")
            else {
                continue;
            };
            for point in &mut weapon.info.children[root].children {
                let Some(list) = point.children.iter_mut().find(|n| n.tag == "Components") else {
                    continue;
                };
                for link in &mut list.children {
                    if let Some(name) = link.children.iter_mut().find(|n| n.tag == "Name")
                        && hash_name(&name.text) == previous
                    {
                        name.text = id.into();
                        linked.push(index);
                    }
                }
            }
        }
    }
    project.components[index].info.children[field].text = id.into();
    Ok(linked)
}

/// Returns the weapon rows changed indirectly by a component rename.
pub fn apply_fields(
    project: &mut WeaponPackProject,
    targets: &std::collections::BTreeSet<(bool, usize)>,
    indices: &[usize],
    attr: Option<usize>,
    value: &str,
) -> Result<Vec<usize>> {
    ensure!(!indices.is_empty() && !targets.is_empty(), "Select a field");
    let mut expected = None;
    let mut mount: Option<&str> = None;
    let mut rename = None;
    for &(component, index) in targets {
        let mut node = if component {
            project.components.get(index).map(|e| &e.info)
        } else {
            project.weapons.get(index).map(|e| &e.info)
        }
        .context("Entry no longer exists")?;
        let mut path = Vec::new();
        for &part in indices {
            let child = node
                .children
                .get(part)
                .context("Field missing from selection")?;
            if targets.len() > 1 && node.tag == "AttachPoints" {
                let bone = child.field("AttachBone");
                ensure!(
                    !bone.is_empty() && mount.is_none_or(|first| first.eq_ignore_ascii_case(bone)),
                    "Select attachments on matching weapon bones"
                );
                mount = Some(bone);
            }
            node = child;
            path.push(node.tag.as_str());
        }
        if indices.len() == 1 && node.tag == "Name" && attr.is_none() {
            ensure!(targets.len() == 1, "Rename one entry at a time");
            rename = Some((component, index));
        }
        if let Some(i) = attr {
            let (key, old) = node
                .attributes
                .get(i)
                .context("Attribute missing from selection")?;
            path.push(key);
            if matches!(key.as_str(), "x" | "y" | "z") || old.parse::<f64>().is_ok() {
                ensure!(
                    value.parse::<f64>().is_ok_and(f64::is_finite),
                    "Enter a finite number"
                );
            }
        }
        ensure!(
            expected
                .as_ref()
                .is_none_or(|(kind, fields)| *kind == component && *fields == path),
            "Select entries with matching fields"
        );
        expected = Some((component, path));
    }
    if let Some((component, index)) = rename {
        let id = value.trim().to_ascii_uppercase();
        return if component {
            rename_component(project, index, indices[0], &id)
        } else {
            project.rename_weapon(index, &id)?;
            Ok(Vec::new())
        };
    }
    // The immutable pass verified every path before changing any entry.
    for &(component, index) in targets {
        let mut node = if component {
            &mut project.components[index].info
        } else {
            &mut project.weapons[index].info
        };
        for &part in indices {
            node = &mut node.children[part];
        }
        if let Some(i) = attr {
            node.attributes[i].1 = value.into();
        } else {
            node.text = value.into();
        }
    }
    Ok(Vec::new())
}

// Always check for interrupted edits, including explicit opens after a crash.
pub(super) fn open_project(folder: PathBuf) -> Result<JobResult> {
    let stamp = project_tools::stamp(&folder);
    let saved = WeaponPackProject::load(&folder)?;
    project_tools::check(&folder, stamp)?;
    Ok(match recover(&folder) {
        Some(snapshot) => {
            JobResult::Recovered(folder, saved, ProjectSnapshot(Arc::new(snapshot)), stamp)
        }
        None => JobResult::Opened(folder, saved, stamp),
    })
}

pub fn recover(folder: &Path) -> Option<WeaponPackProject> {
    let staged = folder.join(".recovery/project.json");
    let saved = folder.join("project.json");
    if staged.metadata().ok()?.modified().ok()? <= saved.metadata().ok()?.modified().ok()? {
        return None;
    }
    WeaponPackProject::load_manifest(&staged).ok()
}

#[cfg(test)]
mod tests {
    use super::{History, ProjectSnapshot, apply_fields, diff, recover};
    use anyhow::Result;
    use std::{collections::BTreeSet, sync::Arc};
    use vweapons_core::{Archetype, ComponentEntry, Node, WeaponPackProject};

    #[test]
    fn diff_reports_omissions_only_after_the_limit() {
        for changes in [499, 500, 501] {
            let mut next = vec![1; changes];
            next.resize(502, 0);
            let mut lines = vec![];
            diff(
                "",
                &serde_json::json!({"entries": vec![0; 502]}),
                &serde_json::json!({"entries": next}),
                &mut lines,
            );
            assert_eq!(lines.len(), changes);
            assert_eq!(
                lines.last().unwrap() == "More changes omitted",
                changes > 500
            );
        }
    }

    fn linked_project() -> Result<WeaponPackProject> {
        let mut project = WeaponPackProject::new("demo");
        for id in ["COMPONENT_ONE", "COMPONENT_TWO"] {
            project.components.push(ComponentEntry {
                info: Node::parse(&format!("<Item><Name>{id}</Name></Item>"))?,
                assets: vec![],
            });
        }
        for (id, bone) in [("WEAPON_ONE", "WAPClip"), ("WEAPON_TWO", "WAPGrip")] {
            project.add_base_weapon(id, Archetype::Pistol, None, "demo", vec![])?;
            project.weapons.last_mut().unwrap().info = Node::parse(&format!(
                "<Item><Name>{id}</Name><AttachPoints><Item><AttachBone>{bone}</AttachBone>
                <Components><Item><Name>component_one</Name></Item>
                <Item><Name>COMPONENT_TWO</Name></Item></Components></Item></AttachPoints>
                <Model>COMPONENT_ONE</Model></Item>"
            ))?;
        }
        Ok(project)
    }

    #[test]
    fn rename_component_updates_only_its_links_and_rejects_collisions() -> Result<()> {
        let mut p = linked_project()?;
        let targets = BTreeSet::from([(true, 0)]);
        let original = p.clone();
        for invalid in ["", "component_two"] {
            assert!(apply_fields(&mut p, &targets, &[0], None, invalid).is_err());
            assert_eq!(p, original);
        }
        assert_eq!(
            apply_fields(&mut p, &targets, &[0], None, " component_new ")?,
            [0, 1]
        );
        assert_eq!(p.components[0].info.field("Name"), "COMPONENT_NEW");
        for weapon in &p.weapons {
            let refs = &weapon.info.children[1].children[0].children[1].children;
            assert_eq!(refs[0].field("Name"), "COMPONENT_NEW");
            assert_eq!(refs[1].field("Name"), "COMPONENT_TWO");
            assert_eq!(weapon.info.field("Model"), "COMPONENT_ONE");
        }
        Ok(())
    }

    #[test]
    fn batch_attachment_edits_require_matching_mounts() -> Result<()> {
        let mut p = linked_project()?;
        let targets = BTreeSet::from([(false, 0), (false, 1)]);
        let path = [1, 0, 1, 0, 0];
        let original = p.clone();
        assert!(apply_fields(&mut p, &targets, &path, None, "COMPONENT_NEW").is_err());
        assert_eq!(p, original);
        p.weapons[1].info.children[1].children[0].children[0].text = "wapclip".into();
        apply_fields(&mut p, &targets, &path, None, "COMPONENT_NEW")?;
        for weapon in &p.weapons {
            let refs = &weapon.info.children[1].children[0].children[1].children;
            assert_eq!(refs[0].field("Name"), "COMPONENT_NEW");
        }
        Ok(())
    }

    #[test]
    fn edits_are_atomic_and_undo_branches() -> Result<()> {
        let mut p = WeaponPackProject::new("demo");
        p.add_base_weapon("WEAPON_ALPHA", Archetype::Pistol, None, "demo", vec![])?;
        p.duplicate_weapon(0)?;
        let mut snapshot = ProjectSnapshot(Arc::new(p));
        let index = snapshot.weapons[0]
            .info
            .children
            .iter()
            .position(|n| n.tag == "Damage")
            .unwrap();
        let mut history = History::default();
        history.record(&snapshot);
        let targets = BTreeSet::from([(false, 0), (false, 1)]);
        let original = snapshot.clone();
        assert!(
            apply_fields(
                &mut snapshot,
                &BTreeSet::from([(false, 0), (false, 99)]),
                &[index],
                Some(0),
                "12"
            )
            .is_err()
        );
        assert!(apply_fields(&mut snapshot, &targets, &[index], Some(0), "NaN").is_err());
        assert_eq!(*original, *snapshot);
        apply_fields(&mut snapshot, &targets, &[index], Some(0), "12")?;
        for entry in &snapshot.weapons {
            assert_eq!(entry.info.children[index].attr("value"), Some("12"));
        }
        history.record(&snapshot);
        assert_eq!(*history.step(false)?, *original);
        assert_eq!(*history.step(true)?, *snapshot);
        let mut other = history.step(false)?;
        other.author = "changed".into();
        history.record(&other);
        assert!(history.step(true).is_err());
        let mut lines = vec![];
        diff(
            "",
            &serde_json::to_value(&*snapshot)?,
            &serde_json::to_value(&*original)?,
            &mut lines,
        );
        let expected = [0, 1].map(|weapon| {
            let prior = original.weapons[weapon].info.children[index]
                .attr("value")
                .unwrap();
            format!(r#"/weapons/{weapon}/info/children/{index}/attributes/0/1   "12" → "{prior}""#)
        });
        assert_eq!(lines, expected);
        Ok(())
    }
    #[test]
    fn recovery_ignores_stale_and_corrupt_snapshots() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut p = WeaponPackProject::new("example");
        p.save(root)?;
        let original = p.clone();
        let checkpoint = root.join(".recovery");
        p.author = "newer".into();
        p.save(&checkpoint)?;
        let file = std::fs::File::options()
            .write(true)
            .open(root.join("project.json"))?;
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000000000))?;
        drop(file);
        assert_eq!(recover(root), Some(p.clone()));
        let super::JobResult::Recovered(_, saved, restored, stamp) =
            super::open_project(root.to_owned())?
        else {
            panic!("Explicit project open missed a newer recovery snapshot");
        };
        assert_eq!(saved, original);
        super::project_tools::check(root, stamp)?;
        assert_eq!(*restored, p);
        assert_eq!(WeaponPackProject::load(root)?, saved);
        std::fs::write(checkpoint.join("project.json"), "broken")?;
        assert!(recover(root).is_none());
        assert!(matches!(
            super::open_project(root.to_owned())?,
            super::JobResult::Opened(..)
        ));
        p.save(&checkpoint)?;
        std::fs::File::options()
            .write(true)
            .open(checkpoint.join("project.json"))?
            .set_modified(std::time::UNIX_EPOCH)?;
        assert!(recover(root).is_none());
        Ok(())
    }
}
