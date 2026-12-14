#![cfg_attr(windows, windows_subsystem = "windows")]
use anyhow::{Context as _, Result, ensure};
use gpui::*;
use std::path::PathBuf;
use vweapons_core::{BuildOptions, ExportGuide, MetaFile, Node, WeaponPackProject, WeaponTemplate};

mod icons;
mod mcp;
mod preferences;
#[cfg(windows)]
mod windows_startup;
mod workbench;
use preferences::{Field as SettingField, Preferences};
use vweapons_core::{Archetype, BaseWeapon};
use workbench::{Drawer, Menu};

type Job = Box<dyn FnOnce() -> Result<JobResult> + Send>;

// Background readers retain their own consistent view. An edit copies the project
// only when another task still owns that version.
#[derive(Clone)]
struct ProjectSnapshot(std::sync::Arc<WeaponPackProject>);

impl std::ops::Deref for ProjectSnapshot {
    type Target = WeaponPackProject;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for ProjectSnapshot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

#[cfg(windows)]
fn native_dialog_job(job: impl FnOnce() -> Result<JobResult> + Send + 'static) -> Job {
    // A fresh thread lets the shell initialize its own single-threaded COM apartment.
    Box::new(move || {
        std::thread::Builder::new()
            .name("native-dialog".into())
            .spawn(job)?
            .join()
            .map_err(|_| anyhow::anyhow!("Native dialog failed"))?
    })
}

#[cfg(all(test, windows))]
mod dialog_tests {
    use super::{JobResult, native_dialog_job};

    #[test]
    fn repeated_cancellation_uses_fresh_threads() {
        let mut previous = std::thread::current().id();
        for _ in 0..32 {
            let (sender, receiver) = std::sync::mpsc::channel();
            let job = native_dialog_job(move || {
                sender.send(std::thread::current().id())?;
                Ok(JobResult::DialogCancelled)
            });
            assert!(receiver.try_recv().is_err());
            assert!(matches!(job(), Ok(JobResult::DialogCancelled)));
            let current = receiver.recv().unwrap();
            assert_ne!(current, std::thread::current().id());
            assert_ne!(current, previous);
            previous = current;
        }
    }

    #[test]
    fn dialog_failure_does_not_prevent_retry() {
        let failed = native_dialog_job(|| anyhow::bail!("picker error"));
        assert_eq!(failed().err().unwrap().to_string(), "picker error");
        let panicked = native_dialog_job(|| panic!("simulated dialog panic"));
        assert_eq!(
            panicked().err().unwrap().to_string(),
            "Native dialog failed"
        );
        let retry = native_dialog_job(|| Ok(JobResult::DialogCompleted(Box::new(|_| Ok(())))));
        assert!(matches!(retry(), Ok(JobResult::DialogCompleted(_))));
    }
}

type DialogAction = Box<dyn FnOnce(&mut Editor) -> Result<()> + Send>;

enum JobResult {
    DialogCompleted(DialogAction),
    Opened(PathBuf, WeaponPackProject),
    DialogCancelled,
    Updated(ProjectSnapshot, String, bool),
    Added(ProjectSnapshot, usize, bool),
    Saved(
        std::collections::BTreeMap<String, String>,
        Vec<String>,
        bool,
        bool,
    ),
    UnchangedSave,
    Exported(PathBuf, ExportGuide),
    Textures(Vec<vweapons_core::TextureInfo>),
    TextureBatch(String),
    Resources(Vec<PathBuf>),
}
struct RecentProject {
    folder: PathBuf,
    name: String,
    weapon_count: Option<usize>,
    modified: Option<std::time::SystemTime>,
}
struct Scrub {
    origin: Pixels,
    initial: f64,
    step: f64,
    decimals: usize,
    moved: bool,
}
struct WeaponDraft {
    archetype: Archetype,
    base: BaseWeapon,
    id: String,
    files: Vec<PathBuf>,
}
struct Editor {
    focus: FocusHandle,
    preferences: Preferences,
    settings_open: bool,
    settings_edit: Option<(SettingField, String, bool)>,
    mcp_server: Option<mcp::LocalServer>,
    weapon_draft: Option<WeaponDraft>,
    draft_edit: bool,
    attachment_picker: Option<(usize, usize)>,
    texture_asset: Option<String>,
    texture_compression: vweapons_core::TextureCompression,
    texture_batch_mips: bool,
    texture_reduction: String,
    texture_reduction_edit: bool,
    texture_entries: Vec<vweapons_core::TextureInfo>,
    rpm_edit: bool,
    stat_drag: Option<workbench::StatDrag>,
    last_backup: Option<std::time::Instant>,
    save_immediately: bool,
    autosave_timer: Option<Task<()>>,
    filter_focus: FocusHandle,
    weapon_filter: String,
    weapon_scroll: UniformListScrollHandle,
    recents: Option<Vec<RecentProject>>,
    busy: bool,
    transferring: bool,
    save_pending: bool,
    dirty_entries: std::collections::BTreeSet<(bool, usize)>,
    render_cache: workbench::RenderCache,
    collapsed_weapons: [bool; 2],
    collapsed_weapon_nodes: std::collections::BTreeSet<workbench::WeaponBranch>,
    organise_menu: Option<workbench::OrganiseMenu>,
    scrub: Option<Scrub>,
    selected_entries: std::collections::BTreeSet<(bool, usize)>,
    entry_menu: Option<Point<Pixels>>,
    refresh_pending: bool,
    preview: Option<(Drawer, std::sync::Arc<Vec<String>>, usize)>,
    job: Option<Job>,
    project: Option<(PathBuf, ProjectSnapshot)>,
    selected: usize,
    components: bool,
    advanced: bool,
    open_section: Option<workbench::Section>,
    resource_candidates: Vec<PathBuf>,
    choices_open: bool,
    replace_on_type: bool,
    menu: Option<Menu>,
    drawer: Option<Drawer>,
    diagnostics: Vec<String>,
    files: std::collections::BTreeMap<String, String>,
    export_options: BuildOptions,
    inventory_edit: Option<(String, bool, String, bool)>,
    finished_export: Option<(PathBuf, ExportGuide)>,
    edit: Option<(Vec<usize>, Option<usize>, String)>,
    status: String,
}

impl Editor {
    fn load_recents(cx: &mut Context<Self>) {
        let job = cx.background_spawn(async {
            let folders = recent_file()
                .and_then(|path| vweapons_core::recent_projects(&path).ok())
                .unwrap_or_default();
            folders
                .into_iter()
                .map(|folder| {
                    let (name, weapon_count) = match WeaponPackProject::summary(&folder) {
                        Ok((name, count)) => (name, Some(count)),
                        Err(_) => (
                            folder
                                .file_name()
                                .unwrap_or(folder.as_os_str())
                                .to_string_lossy()
                                .into_owned(),
                            None,
                        ),
                    };
                    let modified = folder
                        .join("project.json")
                        .metadata()
                        .and_then(|metadata| metadata.modified())
                        .ok();
                    RecentProject {
                        folder,
                        name,
                        weapon_count,
                        modified,
                    }
                })
                .collect()
        });
        cx.spawn(async move |this, cx| {
            let recents = job.await;
            let _ = this.update(cx, |editor, cx| {
                editor.recents = Some(recents);
                cx.notify();
            });
        })
        .detach();
    }
    fn install(&mut self, folder: PathBuf, project: WeaponPackProject) {
        self.open_section = None;
        self.status = format!("Opened {}", project.name);
        if let Some(file) = recent_file() {
            if let Err(error) = vweapons_core::remember_project(&file, &folder, 8) {
                self.status = format!("{} · Recent projects: {error:#}", self.status);
            }
        }
        self.components = project.weapons.is_empty() && !project.components.is_empty();
        self.render_cache.clear();
        self.project = Some((folder, ProjectSnapshot(std::sync::Arc::new(project))));
        self.finished_export = None;
        self.export_options.inventory_items.clear();
        self.inventory_edit = None;
        self.selected = 0;
        self.weapon_filter.clear();
        self.weapon_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.drawer = None;
        self.weapon_draft = None;
        self.draft_edit = false;
        self.attachment_picker = None;
        self.texture_asset = None;
        self.texture_entries.clear();
        self.last_backup = None;
        self.selected_entries.clear();
        self.entry_menu = None;
        self.dirty_entries.clear();
        self.collapsed_weapons = [false; 2];
        self.collapsed_weapon_nodes.clear();
        self.organise_menu = None;

        self.edit = None;
        self.choices_open = false;
        self.refresh_pending = true;
        self.preview = None;
        self.files.clear();
        self.diagnostics.clear();
    }

    fn create(&mut self) -> Result<()> {
        if self.save_pending {
            self.save_immediately = true;
            anyhow::bail!("Saving the current project. Try New Project again when it finishes.");
        }
        let preferences = self.preferences.clone();
        self.dialog_job(move || {
            let Some(folder) = preferences
                .project_dialog()
                .set_title("Create project folder")
                .set_file_name("weapon-project")
                .save_file()
            else {
                return Ok(JobResult::DialogCancelled);
            };
            ensure!(!folder.exists(), "Choose a new project folder");
            let name = folder
                .file_name()
                .context("Missing project name")?
                .to_string_lossy();
            let mut project = WeaponPackProject::new(name.as_ref());
            project.author.clone_from(&preferences.author);
            project.save(&folder)?;
            Ok(JobResult::Opened(folder, project))
        })
    }

    fn pick<T: Send + 'static>(
        &mut self,
        show: impl FnOnce() -> Option<T> + Send + 'static,
        apply: impl FnOnce(&mut Self, T) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        self.dialog_job(move || match show() {
            Some(value) => Ok(JobResult::DialogCompleted(Box::new(move |editor| {
                apply(editor, value)
            }))),
            None => Ok(JobResult::DialogCancelled),
        })
    }

    fn dialog_job(
        &mut self,
        job: impl FnOnce() -> Result<JobResult> + Send + 'static,
    ) -> Result<()> {
        ensure!(
            !self.transferring && self.job.is_none(),
            "Wait for the current project operation"
        );
        // A Windows modal picker pumps messages. Keep it outside GPUI's borrowed
        // foreground context so dispatched tasks can update the app safely.
        #[cfg(windows)]
        {
            self.job = Some(native_dialog_job(job));
        }
        #[cfg(not(windows))]
        {
            match job()? {
                JobResult::Opened(folder, project) => self.install(folder, project),
                JobResult::DialogCompleted(apply) => apply(self)?,
                JobResult::DialogCancelled => {}
                _ => unreachable!("Unexpected project dialog result"),
            }
        }
        Ok(())
    }

    fn add_metadata(&mut self) -> Result<()> {
        ensure!(self.project.is_some(), "Open a project first");
        self.pick(
            move || {
                rfd::FileDialog::new()
                    .add_filter("Metadata or templates", &["meta", "json"])
                    .pick_files()
            },
            |editor, files| {
                let retain = editor.backup_retention();
                let (folder, project) = editor.project.as_mut().context("Open a project first")?;
                let mut updated = project.clone();
                let folder = folder.clone();
                editor.status = "Updating project…".into();
                editor.job = Some(Box::new(move || {
                    for path in files {
                        if path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                        {
                            for file in WeaponTemplate::load(&path)?.metadata {
                                updated.add_metadata(file);
                            }
                        } else {
                            updated
                                .add_metadata(MetaFile::detect(&std::fs::read_to_string(path)?)?);
                        }
                    }
                    updated.compile()?;
                    updated.autosave(&folder, retain)?;
                    let message = "Metadata added".into();
                    Ok(JobResult::Updated(updated, message, retain > 0))
                }));
                Ok(())
            },
        )
    }

    fn add_assets(&mut self) -> Result<()> {
        ensure!(self.project.is_some(), "Open a project first");
        self.pick(
            move || {
                rfd::FileDialog::new()
                    .add_filter("Streaming assets", &["ydr", "ytd"])
                    .pick_files()
            },
            |editor, files| {
                let retain = editor.backup_retention();
                let (folder, project) = editor.project.as_mut().context("Open a project first")?;
                let mut updated = project.clone();
                let folder = folder.clone();
                editor.status = "Updating project…".into();
                editor.job = Some(Box::new(move || {
                    for path in files {
                        updated.add_asset(&folder, &path)?;
                    }
                    updated.autosave(&folder, retain)?;
                    let message = format!("{} streaming assets", updated.assets.len());
                    Ok(JobResult::Updated(updated, message, retain > 0))
                }));
                Ok(())
            },
        )
    }

    fn reveal_entry_asset(&mut self) -> Result<()> {
        #[cfg(any(windows, target_os = "macos"))]
        if let Some((folder, project)) = &self.project {
            let assets = if self.components {
                project
                    .components
                    .get(self.selected)
                    .map(|entry| &entry.assets)
            } else {
                project
                    .weapons
                    .get(self.selected)
                    .map(|entry| &entry.assets)
            };
            if let Some(path) = assets.and_then(|assets| {
                assets
                    .iter()
                    .map(|asset| folder.join("assets").join(asset))
                    .find(|path| path.is_file())
            }) {
                #[cfg(windows)]
                std::process::Command::new("explorer.exe")
                    .arg(format!("/select,{}", path.display()))
                    .spawn()?;
                #[cfg(target_os = "macos")]
                std::process::Command::new("open")
                    .arg("-R")
                    .arg(path)
                    .spawn()?;
                return Ok(());
            }
        }
        self.open_asset_folder()
    }
    fn open_asset_folder(&mut self) -> Result<()> {
        let (folder, _) = self.project.as_ref().context("Open a project first")?;
        Self::open_folder(&folder.join("assets"))
    }

    fn open_folder(folder: &std::path::Path) -> Result<()> {
        if cfg!(target_os = "windows") {
            std::process::Command::new("explorer.exe")
                .arg(folder)
                .spawn()?;
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(folder).spawn()?;
        } else {
            std::process::Command::new("xdg-open").arg(folder).spawn()?;
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    fn open_codewalker(&mut self) -> Result<()> {
        let program = if let Some(program) = self.preferences.codewalker_path() {
            program
        } else {
            return self.pick(
                || {
                    rfd::FileDialog::new()
                        .set_title("Select CodeWalker.exe")
                        .add_filter("Windows executable", &["exe"])
                        .pick_file()
                },
                |editor, program| {
                    editor.preferences.codewalker = Some(program.clone());
                    editor.preferences.save()?;
                    editor.launch_codewalker(program)
                },
            );
        };
        self.launch_codewalker(program)
    }

    #[cfg(windows)]
    fn launch_codewalker(&mut self, program: PathBuf) -> Result<()> {
        std::process::Command::new(&program)
            .current_dir(program.parent().context("Missing CodeWalker directory")?)
            .arg("explorer")
            .spawn()?;
        self.open_asset_folder()?;
        self.status = "Opened CodeWalker and the project assets folder.".into();
        Ok(())
    }
    fn open(&mut self) -> Result<()> {
        #[cfg(windows)]
        let preferences = self.preferences.clone();
        #[cfg(windows)]
        return self.dialog_job(move || {
            let Some(path) = preferences
                .project_dialog()
                .add_filter("Project JSON", &["json"])
                .pick_file()
            else {
                return Ok(JobResult::DialogCancelled);
            };
            let folder = path.parent().context("Missing project folder")?.to_owned();
            let project = WeaponPackProject::load(&folder)?;
            Ok(JobResult::Opened(folder, project))
        });
        #[cfg(not(windows))]
        {
            if let Some(path) = self
                .preferences
                .project_dialog()
                .add_filter("Project JSON", &["json"])
                .pick_file()
            {
                let folder = path.parent().context("Missing project folder")?.to_owned();
                self.queue_open(folder);
            }
            Ok(())
        }
    }

    fn queue_open(&mut self, folder: PathBuf) {
        self.status = "Opening project…".into();
        self.job = Some(Box::new(move || {
            let project = WeaponPackProject::load(&folder)?;
            Ok(JobResult::Opened(folder, project))
        }));
    }
    fn import(&mut self, replacement: bool) -> Result<()> {
        self.pick(
            move || {
                let dialog = rfd::FileDialog::new();
                if replacement {
                    dialog.add_filter("Weapon metadata", &["meta"]).pick_file()
                } else {
                    dialog.pick_folder()
                }
            },
            move |editor, source| editor.import_path(source, replacement),
        )
    }

    fn import_path(&mut self, source: PathBuf, replacement: bool) -> Result<()> {
        if !replacement && !source.join("fxmanifest.lua").is_file() {
            self.status = "Searching subfolders…".into();
            self.job = Some(Box::new(move || {
                let candidates = walkdir::WalkDir::new(&source)
                    .min_depth(2)
                    .sort_by_file_name()
                    .into_iter()
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| {
                        entry.file_type().is_file() && entry.file_name() == "fxmanifest.lua"
                    })
                    .filter_map(|entry| entry.path().parent().map(PathBuf::from))
                    .collect::<Vec<_>>();
                ensure!(
                    !candidates.is_empty(),
                    "No fxmanifest.lua found inside {}",
                    source.display()
                );
                Ok(JobResult::Resources(candidates))
            }));
            return Ok(());
        }
        let preferences = self.preferences.clone();
        self.pick(
            move || {
                preferences
                    .project_dialog()
                    .set_title("Create project folder")
                    .set_file_name("weapon-project")
                    .save_file()
            },
            move |editor, folder| {
                editor.status = "Importing resource…".into();
                editor.job = Some(Box::new(move || {
                    let project = if replacement {
                        WeaponPackProject::import_replacement(&source, &folder)?
                    } else {
                        WeaponPackProject::import(&source, &folder)?
                    };
                    Ok(JobResult::Opened(folder, project))
                }));
                Ok(())
            },
        )
    }

    fn dropped(&mut self, paths: &ExternalPaths) -> Result<()> {
        if self.weapon_draft.is_some() && !self.settings_open {
            return self.add_draft_files(paths.paths().to_vec());
        }
        ensure!(!self.busy, "Wait for the current project operation");
        let [path] = paths.paths() else {
            anyhow::bail!("Drop one project, resource folder, or replacement file")
        };
        if path.join("project.json").is_file() {
            self.queue_open(path.clone());
        } else if path.is_dir() {
            self.import_path(path.clone(), false)?;
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("meta"))
        {
            self.import_path(path.clone(), true)?;
        } else if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("project.json"))
        {
            let folder = path.parent().context("Missing project folder")?.to_owned();
            self.queue_open(folder);
        } else {
            anyhow::bail!("Drop a project folder, FiveM resource folder, or replacement .meta");
        }
        Ok(())
    }

    fn refresh_diagnostics(&mut self) {
        self.refresh_pending = true;
    }

    fn save(&mut self) -> Result<()> {
        ensure!(!self.transferring, "Wait for the current project operation");
        self.project.as_ref().context("Open a project first")?;
        self.save_pending = true;
        self.save_immediately = true;
        self.status = "Saving…".into();
        Ok(())
    }

    fn export_to_fxserver(&mut self) -> Result<()> {
        let resources = self
            .preferences
            .fxserver
            .as_ref()
            .filter(|path| path.is_dir())
            .context("Choose the FXServer resources folder in Settings")?;
        self.queue_export(resources.join(self.export_resource_name()?), false)
    }

    fn export_resource_name(&self) -> Result<String> {
        let (_, project) = self.project.as_ref().context("Open a project first")?;
        let name: String = project
            .name
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' {
                    ch.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        Ok(if name.trim_matches('_').is_empty() {
            "weapon_pack".into()
        } else {
            name
        })
    }

    fn build(&mut self, zip: bool) -> Result<()> {
        let mut name = self.export_resource_name()?;
        if zip {
            name.push_str(".zip");
        }
        self.pick(
            move || {
                rfd::FileDialog::new()
                    .set_title("Export to a new destination")
                    .set_file_name(name)
                    .save_file()
            },
            move |editor, destination| editor.queue_export(destination, zip),
        )
    }

    fn queue_export(&mut self, destination: PathBuf, zip: bool) -> Result<()> {
        if self.export_options.ox_inventory {
            self.commit_inventory_edit()?;
        }
        if self.edit.is_some() {
            self.apply()?;
        }
        self.save_immediately = true;
        let (folder, project) = self.project.as_ref().context("Open a project first")?;
        let folder = folder.clone();
        let project = project.clone();
        let options = self.export_options.clone();
        self.status = "Exporting resource…".into();
        self.job = Some(Box::new(move || {
            let guide = if zip {
                project.build_zip(&folder, &destination, options)?
            } else {
                project.build(&folder, &destination, options)?
            };
            Ok(JobResult::Exported(destination, guide))
        }));
        Ok(())
    }

    fn entry(&self) -> Option<&Node> {
        let project = &self.project.as_ref()?.1;
        if self.components {
            project
                .components
                .get(self.selected)
                .map(|entry| &entry.info)
        } else {
            project.weapons.get(self.selected).map(|entry| &entry.info)
        }
    }

    fn apply(&mut self) -> Result<()> {
        ensure!(!self.transferring, "Wait for the current resource transfer");
        if self.edit.is_some() && self.replace_on_type && !self.choices_open {
            self.edit = None;
            self.rpm_edit = false;
            self.preview = None;
            return Ok(());
        }
        let (indices, attr, value) = self.edit.as_ref().context("Select a field first")?;
        let converted;
        let value = if self.rpm_edit {
            let rpm: f64 = value
                .parse()
                .context("Enter fire rate in rounds per minute")?;
            ensure!(
                rpm.is_finite() && rpm > 0.,
                "Fire rate must be greater than zero"
            );
            converted = format!("{:.6}", 60. / rpm);
            &converted
        } else {
            value
        };
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let rename = !self.components
            && attr.is_none()
            && indices.len() == 1
            && project
                .weapons
                .get(self.selected)
                .and_then(|weapon| weapon.info.children.get(indices[0]))
                .is_some_and(|child| child.tag == "Name");
        if rename {
            project.rename_weapon(self.selected, &value.trim().to_ascii_uppercase())?;
        }
        let mut node = if self.components {
            &mut project.components[self.selected].info
        } else {
            &mut project.weapons[self.selected].info
        };
        let sidebar_changed = indices.first().is_some_and(|&index| {
            matches!(
                node.children[index].tag.as_str(),
                "Name" | "Group" | "AttachPoints"
            )
        });
        for &index in indices {
            node = &mut node.children[index];
        }
        if let Some(index) = *attr {
            let (key, previous) = &mut node.attributes[index];
            if matches!(key.as_str(), "x" | "y" | "z") || previous.parse::<f64>().is_ok() {
                ensure!(
                    value.parse::<f64>().is_ok_and(f64::is_finite),
                    "Enter a finite number"
                );
            }
            previous.clone_from(value);
        } else if !rename {
            node.text.clone_from(value);
        }
        self.edit = None;
        self.choices_open = false;
        self.preview = None;
        if sidebar_changed {
            self.render_cache.clear();
        } else {
            self.render_cache.clear_inspector();
        }
        self.save_pending = true;
        self.dirty_entries.insert((self.components, self.selected));
        self.rpm_edit = false;
        self.status = "Saving edit…".into();
        Ok(())
    }

    fn apply_preferences(&mut self, preferences: Preferences) -> Result<()> {
        let changed = preferences.mcp_port != self.preferences.mcp_port;
        let server = if preferences.mcp_enabled && (changed || self.mcp_server.is_none()) {
            Some(mcp::LocalServer::start(preferences.mcp_port)?)
        } else {
            None
        };
        preferences.save()?;
        if !preferences.mcp_enabled || changed || server.is_some() {
            self.mcp_server = server;
        }
        self.preferences = preferences;
        Ok(())
    }

    fn start_weapon_draft(&mut self) -> Result<()> {
        self.project
            .as_ref()
            .context("Create or open a project first")?;
        self.weapon_draft = Some(WeaponDraft {
            archetype: Archetype::Pistol,
            base: BaseWeapon::Pistol,
            id: self.preferences.prefix.clone(),
            files: Vec::new(),
        });
        self.drawer = None;
        self.draft_edit = false;
        Ok(())
    }

    fn add_draft_files(&mut self, files: Vec<PathBuf>) -> Result<()> {
        let draft = self
            .weapon_draft
            .as_mut()
            .context("Open the Add Weapon form first")?;
        for file in files {
            let extension = file.extension().and_then(|ext| ext.to_str()).unwrap_or("");
            ensure!(
                file.is_file()
                    && (extension.eq_ignore_ascii_case("ydr")
                        || extension.eq_ignore_ascii_case("ytd")),
                "Choose .ydr or .ytd files"
            );
            if extension.eq_ignore_ascii_case("ydr") && self.preferences.pair_textures {
                let dictionary = file.with_extension("ytd");
                if dictionary.is_file() && !draft.files.contains(&dictionary) {
                    draft.files.push(dictionary);
                }
            }
            if !draft.files.contains(&file) {
                draft.files.push(file);
            }
        }
        Ok(())
    }

    fn finish_weapon_draft(&mut self) -> Result<()> {
        let draft = self
            .weapon_draft
            .as_ref()
            .context("Open Add Weapon first")?;
        let (folder, project) = self.project.as_ref().context("Open a project first")?;
        let id = draft.id.trim().to_ascii_uppercase();
        project.check_weapon_id(&id, None)?;
        let mut updated = project.clone();
        let folder = folder.clone();
        let files = draft.files.clone();
        let archetype = draft.archetype;
        let base = draft.base;
        let model = files
            .iter()
            .find_map(|path| {
                let extension = path.extension()?.to_str()?;
                let stem = path.file_stem()?.to_str()?;
                (extension.eq_ignore_ascii_case("ydr")
                    && !stem.ends_with("_hi")
                    && !stem.ends_with("+hi"))
                .then_some(stem.to_owned())
            })
            .context("Choose the main .ydr model first")?;
        let retain = self.backup_retention();
        self.job = Some(Box::new(move || {
            let mut assets = Vec::new();
            for file in files {
                assets.push(updated.add_asset(&folder, &file)?);
            }
            updated.add_base_weapon(&id, archetype, Some(base), &model, assets)?;
            updated.compile()?;
            updated.autosave(&folder, retain)?;
            let index = updated.weapons.len() - 1;
            Ok(JobResult::Added(updated, index, retain > 0))
        }));
        self.status = "Adding weapon…".into();
        Ok(())
    }

    fn optimise_all_ytds(&mut self) -> Result<()> {
        ensure!(
            !self.busy && !self.transferring,
            "Wait for the current project operation"
        );
        let (folder, project) = self.project.as_ref().context("Open a project first")?;
        let files: Vec<_> = project
            .assets
            .iter()
            .filter(|asset| {
                std::path::Path::new(asset)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
            })
            .cloned()
            .collect();
        ensure!(!files.is_empty(), "This project has no YTD files");
        let reduction = self
            .texture_reduction
            .parse::<u8>()
            .ok()
            .filter(|value| *value < 100)
            .context("Enter a reduction between 0 and 99 percent in the texture settings")?;
        let compression = self.texture_compression;
        let generate_mips = self.texture_batch_mips;
        let folder = folder.clone();
        // Texture operations only need the asset names, not the editable metadata.
        let mut project = WeaponPackProject::new("");
        project.assets.extend(files.iter().cloned());
        self.texture_asset = None;
        self.texture_entries.clear();
        self.texture_reduction_edit = false;
        self.status = format!("Optimising {} YTD files...", files.len());
        self.job = Some(Box::new(move || {
            let mut updated = 0;
            let mut unchanged = 0;
            let mut errors = Vec::new();
            let mut below_target = 0;
            let optimise = |asset: &str| {
                if generate_mips {
                    project.optimise_ytd_with_mips(&folder, asset, compression, reduction)
                } else {
                    project
                        .optimise_texture_asset(&folder, asset, None, compression, reduction)
                        .map(|result| (result.is_some(), 0))
                }
            };
            let unique_names = files
                .iter()
                .map(|asset| asset.to_ascii_lowercase())
                .collect::<std::collections::HashSet<_>>()
                .len()
                == files.len();
            let workers = if unique_names {
                std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .min(4)
                    .min(files.len())
            } else {
                1
            };
            let mut results = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for offset in 0..workers {
                    let files = &files;
                    let optimise = &optimise;
                    handles.push(scope.spawn(move || {
                        (offset..files.len())
                            .step_by(workers)
                            .map(|index| (index, optimise(&files[index])))
                            .collect::<Vec<_>>()
                    }));
                }
                let mut results = Vec::with_capacity(files.len());
                for handle in handles {
                    results.extend(
                        handle
                            .join()
                            .map_err(|_| anyhow::anyhow!("Texture worker stopped unexpectedly"))?,
                    );
                }
                Ok::<_, anyhow::Error>(results)
            })?;
            results.sort_unstable_by_key(|(index, _)| *index);
            for (index, result) in results {
                let asset = &files[index];
                match result {
                    Ok((changed, shortfall)) => {
                        updated += usize::from(changed);
                        unchanged += usize::from(!changed);
                        below_target += shortfall;
                    }
                    Err(error) => errors.push(format!("{asset}: {error:#}")),
                }
            }
            let mut summary = format!(
                "YTD optimisation: {updated} updated, {unchanged} unchanged, {} failed",
                errors.len()
            );
            if generate_mips {
                summary.push_str(&format!(" | {below_target} textures below 9 mip levels"));
            }
            if let Some(first) = errors.first() {
                summary.push_str(&format!(" | {first}"));
            }
            Ok(JobResult::TextureBatch(summary))
        }));
        Ok(())
    }

    fn queue_mip_generation(&mut self, asset: String, index: usize, halve: bool) -> Result<()> {
        ensure!(
            !self.busy && !self.transferring,
            "Wait for the current project operation"
        );
        let (folder, project) = self
            .project
            .as_ref()
            .context("Open a project first")?
            .clone();
        self.status = "Generating mipmaps...".into();
        self.job = Some(Box::new(move || {
            Ok(JobResult::Textures(
                project.generate_texture_mips(&folder, &asset, index, halve)?,
            ))
        }));
        Ok(())
    }

    fn queue_textures(&mut self, asset: String, selection: Option<Option<usize>>) -> Result<()> {
        ensure!(!self.busy, "Wait for the current project operation");
        let (folder, project) = self.project.as_ref().context("Open a project first")?;
        let compression = self.texture_compression;
        let reduction = if selection.is_some() {
            self.texture_reduction
                .parse::<u8>()
                .ok()
                .filter(|value| *value < 100)
                .context("Enter a reduction between 0 and 99 percent")?
        } else {
            0
        };
        self.texture_reduction_edit = false;
        self.texture_asset = Some(asset.clone());
        self.drawer = None;
        if selection.is_none() {
            self.texture_entries.clear();
        }
        let (folder, project) = (folder.clone(), project.clone());
        self.status = if selection.is_some() {
            "Optimising texture…"
        } else {
            "Reading textures…"
        }
        .into();
        self.job = Some(Box::new(move || {
            let textures = match selection {
                Some(index) => {
                    project.optimise_textures(&folder, &asset, index, compression, reduction)?
                }
                None => project.textures(&folder, &asset)?,
            };
            Ok(JobResult::Textures(textures))
        }));
        Ok(())
    }
    fn replace_project_asset(&mut self, name: String) -> Result<()> {
        ensure!(!self.busy, "Wait for the current project operation");
        let offering = name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .context("Unknown asset type")?;
        let offering = offering.to_owned();
        self.pick(
            move || {
                rfd::FileDialog::new()
                    .add_filter("Matching asset type", &[offering])
                    .pick_file()
            },
            move |editor, source| {
                let (folder, project) = editor.project.as_ref().context("Open a project first")?;
                let (folder, project) = (folder.clone(), project.clone());
                editor.job = Some(Box::new(move || {
                    project.replace_asset(&folder, &name, &source)?;
                    Ok(JobResult::Updated(
                        project,
                        format!("Replaced {name}"),
                        false,
                    ))
                }));
                Ok(())
            },
        )
    }

    fn duplicate_selected_weapon(&mut self) -> Result<()> {
        ensure!(
            !self.transferring && !self.components,
            "Select a weapon first"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let index = project.duplicate_weapon(self.selected)?;
        self.selected = index;
        self.selected_entries.clear();
        self.preview = None;
        self.dirty_entries.insert((false, index));
        self.render_cache.clear();
        self.save_pending = true;
        self.status = "Saving duplicate…".into();
        Ok(())
    }

    fn delete_selected_weapon(&mut self) -> Result<()> {
        ensure!(
            !self.transferring && !self.components,
            "Select a weapon first"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let name = project
            .weapons
            .get(self.selected)
            .context("Select a weapon first")?
            .info
            .field("Name");
        let name = name.to_owned();
        let selected = self.selected;
        self.pick(
            move || {
                let confirm = rfd::MessageDialog::new()
            .set_title("Delete weapon")
            .set_description(format!(
                "Remove {name} from this project? Its model and texture files stay in the project."
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
                (confirm == rfd::MessageDialogResult::Yes).then_some(())
            },
            move |editor, ()| {
                ensure!(
                    !editor.components && editor.selected == selected,
                    "Selection changed. Delete cancelled."
                );
                let (_, project) = editor.project.as_mut().context("Open a project first")?;
                project.remove_weapon(editor.selected)?;
                editor.selected = editor.selected.min(project.weapons.len().saturating_sub(1));
                editor.selected_entries.clear();
                editor.dirty_entries.clear();
                editor.edit = None;
                editor.preview = None;
                editor.render_cache.clear();
                editor.save_pending = true;
                editor.status = "Saving changes…".into();
                Ok(())
            },
        )
    }
    fn commit_inventory_edit(&mut self) -> Result<()> {
        let Some((id, weight, text, _)) = &self.inventory_edit else {
            return Ok(());
        };
        let (_, project) = self.project.as_ref().context("Open a project first")?;
        let weapon = project
            .weapons
            .iter()
            .find(|weapon| weapon.info.field("Name") == id)
            .context("Weapon no longer exists")?;
        let item = self
            .export_options
            .inventory_items
            .entry(id.clone())
            .or_insert_with(|| weapon.inventory_item());
        if *weight {
            item.weight = text
                .trim()
                .parse()
                .context("Weight must be a whole number in grams")?;
        } else {
            ensure!(!text.trim().is_empty(), "Enter an inventory label");
            item.label = text.trim().into();
        }
        self.inventory_edit = None;
        Ok(())
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu == Some(Menu::Export) && self.inventory_edit.is_some() {
            match event.keystroke.key.as_str() {
                "enter" | "tab" => {
                    let result = self.commit_inventory_edit();
                    self.report(result, cx);
                }
                "escape" => {
                    self.inventory_edit = None;
                    cx.notify();
                }
                _ => {
                    if let Some((_, _, text, replace)) = &mut self.inventory_edit {
                        edit_simple_buffer(text, replace, &event.keystroke, cx);
                        cx.notify();
                    }
                }
            }
            return;
        }
        if self.entry_menu.is_some() && self.organise_menu.is_some() {
            let key = &event.keystroke;
            if key.key == "escape" {
                self.entry_menu = None;
                self.organise_menu = None;
                cx.notify();
                return;
            }
            if let Some(workbench::OrganiseMenu::NewFolder { name, replace, .. }) =
                &mut self.organise_menu
            {
                if key.key == "enter" {
                    let result = self.create_sidebar_folder();
                    self.report(result, cx);
                } else {
                    edit_simple_buffer(name, replace, key, cx);
                    cx.notify();
                }
                return;
            }
        }
        if self.menu == Some(Menu::YtdConfirmation) && event.keystroke.key == "escape" {
            self.menu = None;
            self.texture_reduction_edit = false;
            cx.notify();
            return;
        }
        if (self.texture_asset.is_some() || self.menu == Some(Menu::YtdConfirmation))
            && self.texture_reduction_edit
        {
            let key = &event.keystroke;
            match key.key.as_str() {
                "enter" | "escape" | "tab" => self.texture_reduction_edit = false,
                "backspace" => {
                    self.texture_reduction.pop();
                }
                _ => {
                    if let Some(text) = &key.key_char {
                        if self.texture_reduction.len() < 2
                            && text.len() == 1
                            && text.bytes().all(|ch| ch.is_ascii_digit())
                        {
                            self.texture_reduction.push_str(text);
                        }
                    }
                }
            }
            cx.notify();
            return;
        }
        let key = &event.keystroke;
        if shortcut_modifier(&key.modifiers) && (key.key == "," || key.key == "comma") {
            self.settings_open = !self.settings_open;
            self.settings_edit = None;
            cx.notify();
            return;
        }
        if self.settings_open {
            if let Some((field, buffer, replace)) = &mut self.settings_edit {
                if key.key == "enter" {
                    let mut preferences = self.preferences.clone();
                    let result = field
                        .apply(&mut preferences, buffer)
                        .and_then(|()| self.apply_preferences(preferences));
                    if result.is_ok() {
                        self.settings_edit = None;
                    }
                    self.report(result, cx);
                    return;
                }
                if key.key == "escape" {
                    self.settings_edit = None;
                } else {
                    edit_simple_buffer(buffer, replace, key, cx);
                }
            } else if key.key == "escape" {
                self.settings_open = false;
            }
            cx.notify();
            return;
        }
        if self.draft_edit {
            if let Some(draft) = &mut self.weapon_draft {
                if matches!(key.key.as_str(), "enter" | "escape") {
                    self.draft_edit = false;
                } else {
                    edit_simple_buffer(&mut draft.id, &mut false, key, cx);
                }
            }
            cx.notify();
            return;
        }
        if shortcut_modifier(&key.modifiers) && key.key == "f" && self.project.is_some() {
            window.focus(&self.filter_focus, cx);
            cx.notify();
            return;
        }
        if self.filter_focus.is_focused(window) {
            match key.key.as_str() {
                "escape" => {
                    self.weapon_filter.clear();
                    window.focus(&self.focus, cx);
                }
                "backspace" => {
                    self.weapon_filter.pop();
                }
                "a" if shortcut_modifier(&key.modifiers) => self.weapon_filter.clear(),
                "v" if shortcut_modifier(&key.modifiers) => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.weapon_filter.push_str(text.trim());
                    }
                }
                _ if shortcut_modifier(&key.modifiers) || key.modifiers.alt => {}
                _ => {
                    if let Some(text) = &key.key_char {
                        self.weapon_filter.push_str(text);
                    }
                }
            }
            if !matches!(key.key.as_str(), "s" | "e") || !shortcut_modifier(&key.modifiers) {
                self.weapon_scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
                return;
            }
        }
        let result = match key.key.as_str() {
            "e" if shortcut_modifier(&key.modifiers) && self.project.is_some() => {
                self.menu = Some(Menu::Export);
                Ok(())
            }
            "s" if shortcut_modifier(&key.modifiers) && self.project.is_some() => {
                if self.edit.is_some() {
                    self.apply()
                } else {
                    self.save()
                }
            }
            "enter" if self.edit.is_some() && !self.choices_open => self.apply(),
            "escape" => {
                self.edit = None;
                self.menu = None;
                self.entry_menu = None;
                self.attachment_picker = None;
                self.texture_asset = None;
                self.texture_entries.clear();
                self.scrub = None;
                self.stat_drag = None;
                self.choices_open = false;
                Ok(())
            }
            _ => {
                if let Some((_, _, buffer)) = &mut self.edit
                    && !self.choices_open
                {
                    match key.key.as_str() {
                        "backspace" => {
                            if self.replace_on_type {
                                buffer.clear();
                            } else {
                                buffer.pop();
                            }
                            self.replace_on_type = false;
                        }
                        "a" if shortcut_modifier(&key.modifiers) => {
                            buffer.clear();
                            self.replace_on_type = false;
                        }
                        "v" if shortcut_modifier(&key.modifiers) => {
                            if let Some(text) =
                                cx.read_from_clipboard().and_then(|item| item.text())
                            {
                                if self.replace_on_type {
                                    buffer.clear();
                                }
                                self.replace_on_type = false;
                                buffer.push_str(&text);
                            }
                        }
                        _ if !shortcut_modifier(&key.modifiers) && !key.modifiers.alt => {
                            if let Some(text) = &key.key_char {
                                if self.replace_on_type {
                                    buffer.clear();
                                }
                                self.replace_on_type = false;
                                buffer.push_str(text);
                            }
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        };
        self.preview = None;
        self.report(result, cx);
    }

    fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.save_pending {
            self.save_immediately = true;
            self.start_job(cx);
            self.status = "Saving changes before closing…".into();
            cx.notify();
            return false;
        }
        !self.busy
    }

    fn backup_retention(&self) -> usize {
        let interval = std::time::Duration::from_secs(self.preferences.backup_seconds.into());
        if self
            .last_backup
            .is_none_or(|last| last.elapsed() >= interval)
        {
            self.preferences.backup_count
        } else {
            0
        }
    }

    fn start_job(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let delay = self.preferences.autosave_seconds;
        if self.save_pending && delay != 0 && !self.save_immediately && self.job.is_none() {
            if self.autosave_timer.is_none() {
                self.autosave_timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(delay.into()))
                        .await;
                    let _ = this.update(cx, |editor, cx| {
                        editor.autosave_timer.take();
                        editor.save_immediately = true;
                        editor.start_job(cx);
                        cx.notify();
                    });
                }));
            }
            return;
        }
        self.autosave_timer.take();
        self.save_immediately = false;
        let job = if self.save_pending || self.refresh_pending {
            let refresh = std::mem::take(&mut self.refresh_pending);
            let save = std::mem::take(&mut self.save_pending);
            let retain = self.backup_retention();
            let Some((folder, project)) = self.project.clone() else {
                return;
            };
            Box::new(move || {
                let changed = save && project.autosave(&folder, retain)?;
                if !changed && !refresh {
                    return Ok(JobResult::UnchangedSave);
                }
                let mut diagnostics = project.validation_warnings(&folder);
                let files = project.compile().unwrap_or_else(|error| {
                    diagnostics.insert(0, format!("{error:#}"));
                    Default::default()
                });
                Ok(JobResult::Saved(
                    files,
                    diagnostics,
                    save,
                    changed && retain > 0,
                ))
            }) as Job
        } else if let Some(job) = self.job.take() {
            self.transferring = true;
            job
        } else {
            return;
        };
        self.busy = true;
        let handle = cx.background_spawn(async move { job() });
        cx.spawn(async move |this, cx| {
            let result = handle.await;
            let _ = this.update(cx, |editor, cx| {
                editor.busy = false;
                editor.transferring = false;
                match result {
                    Ok(JobResult::Saved(files, diagnostics, save, backed_up)) => {
                        if backed_up {
                            editor.last_backup = Some(std::time::Instant::now());
                        }
                        if save && !editor.save_pending {
                            editor.dirty_entries.clear();
                        }
                        if !editor.files.keys().eq(files.keys()) {
                            editor.render_cache.clear();
                        }
                        editor.files = files;
                        editor.diagnostics = diagnostics;
                        editor.preview = None;
                        if editor.status.starts_with("Saving") {
                            editor.status = "Project saved".into();
                        }
                    }
                    Ok(JobResult::UnchangedSave) => {
                        if !editor.save_pending {
                            editor.dirty_entries.clear();
                        }
                        if editor.status.starts_with("Saving") {
                            editor.status = "Project already up to date".into();
                        }
                    }
                    Ok(JobResult::Opened(folder, project)) => editor.install(folder, project),
                    Ok(JobResult::DialogCompleted(apply)) => {
                        if let Err(error) = apply(editor) {
                            editor.status = format!("{error:#}");
                        }
                    }
                    Ok(JobResult::DialogCancelled) => {}
                    Ok(JobResult::Added(project, index, backed_up)) => {
                        if backed_up {
                            editor.last_backup = Some(std::time::Instant::now());
                        }
                        if let Some((_, current)) = &mut editor.project {
                            *current = project;
                            editor.render_cache.clear();
                        }
                        editor.selected = index;
                        editor.components = false;
                        editor.selected_entries.clear();
                        editor.weapon_draft = None;
                        editor.draft_edit = false;
                        editor.refresh_pending = true;
                        editor.status = "Weapon added".into();
                    }
                    Ok(JobResult::Updated(project, message, backed_up)) => {
                        if backed_up {
                            editor.last_backup = Some(std::time::Instant::now());
                        }
                        if let Some((_, current)) = &mut editor.project {
                            *current = project;
                            editor.render_cache.clear();
                        }
                        editor.status = message;
                        editor.refresh_pending = true;
                    }
                    Ok(JobResult::Resources(candidates)) => {
                        editor.resource_candidates = candidates;
                        editor.menu = Some(Menu::Resources);
                        editor.status = "Choose a resource from the folders found.".into();
                    }
                    Ok(JobResult::TextureBatch(summary)) => editor.status = summary,
                    Ok(JobResult::Textures(textures)) => {
                        editor.texture_entries = textures;
                        editor.status = "Textures ready".into();
                    }
                    Ok(JobResult::Exported(path, guide)) => {
                        editor.status = format!("Exported {}", path.display());
                        editor.finished_export = Some((path, guide));
                        editor.menu = Some(Menu::ExportFinished);
                    }
                    Err(error) => {
                        editor.status = format!("{error:#}");
                        if editor.project.is_none() && editor.recents.is_none() {
                            Editor::load_recents(cx);
                        }
                    }
                }
                editor.start_job(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn report(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            self.status = format!("{error:#}");
        }
        self.start_job(cx);
        cx.notify();
    }
}

fn edit_simple_buffer(buffer: &mut String, replace: &mut bool, key: &Keystroke, cx: &mut App) {
    match key.key.as_str() {
        "backspace" => {
            if *replace {
                buffer.clear();
            } else {
                buffer.pop();
            }
            *replace = false;
        }
        "a" if shortcut_modifier(&key.modifiers) => {
            buffer.clear();
            *replace = false;
        }
        _ => {
            let text = if shortcut_modifier(&key.modifiers) && key.key == "v" {
                cx.read_from_clipboard().and_then(|item| item.text())
            } else if !shortcut_modifier(&key.modifiers) && !key.modifiers.alt {
                key.key_char.clone()
            } else {
                None
            };
            if let Some(text) = text {
                if *replace {
                    buffer.clear();
                }
                *replace = false;
                buffer.push_str(&text.replace(['\r', '\n'], ""));
            }
        }
    }
}
fn shortcut_modifier(modifiers: &Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.platform
    } else {
        modifiers.control
    }
}

fn recent_file() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return std::env::var_os("HOME").map(|home| {
            PathBuf::from(home).join("Library/Application Support/vWeaponsStudio/recent.json")
        });
    }
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(|path| {
            PathBuf::from(path)
                .join("vWeaponsStudio")
                .join("recent.json")
        })
}

fn fields(
    node: &Node,
    path: &mut Vec<usize>,
    label: &str,
    out: &mut Vec<(Vec<usize>, Option<usize>, String, String)>,
) {
    if path.is_empty() || !node.children.is_empty() {
        for (index, child) in node.children.iter().enumerate() {
            let segment = if child.tag == "Item" && !child.field("Name").is_empty() {
                child.field("Name")
            } else {
                &child.tag
            };
            let label = if label.is_empty() {
                segment.to_owned()
            } else {
                format!("{label} / {segment}")
            };
            path.push(index);
            fields(child, path, &label, out);
            path.pop();
        }
    } else if node.attributes.is_empty() {
        out.push((path.clone(), None, label.to_owned(), node.text.clone()));
    } else {
        for (index, (key, value)) in node.attributes.iter().enumerate() {
            out.push((
                path.clone(),
                Some(index),
                format!("{label} · {key}"),
                value.clone(),
            ));
        }
    }
}

fn main() -> Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    #[cfg(windows)]
    if args
        .first()
        .is_some_and(|arg| arg.to_string_lossy().starts_with('-'))
    {
        windows_startup::attach_cli_console();
    }
    if args.len() == 1 && (args[0] == "--version" || args[0] == "-V") {
        println!("vWeapons Studio {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--mcp" {
        return mcp::serve();
    }
    #[cfg(windows)]
    if args.len() == 1 && args[0] == "--check-windows" {
        windows_startup::check()?;
        println!("DirectWrite factory, font loader and font collections passed.");
        return Ok(());
    }
    let startup = args.first().filter(|_| args.len() == 1).map(PathBuf::from);
    if !args.is_empty() && startup.is_none() {
        ensure!(
            args.len() == 4 && args[0] == "--convert-replacement",
            "Usage: vweapons-studio --convert-replacement INPUT.meta PROJECT_FOLDER RESOURCE_FOLDER"
        );
        let source = PathBuf::from(&args[1]);
        let folder = PathBuf::from(&args[2]);
        let output = PathBuf::from(&args[3]);
        ensure!(!output.exists(), "Build destination already exists");
        let project = WeaponPackProject::import_replacement(&source, &folder)?;
        project.build(&folder, &output, BuildOptions::default())?;
        println!("Exported {}", output.display());
        return Ok(());
    }
    #[cfg(windows)]
    {
        windows_startup::record_startup_panic();
        // GPUI initializes DirectWrite. The full diagnostic is available via --check-windows.
    }
    Application::new().with_assets(icons::Icons).run(move |cx| {
        cx.intercept_keystrokes(|event, window, cx| {
            if event.keystroke.key == "f11" {
                window.toggle_fullscreen();
                cx.stop_propagation();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(920.), px(550.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("vWeapons Studio".into()),
                    appears_transparent: cfg!(windows),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("vWeapons Studio");
                let editor = cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    let mut editor = Editor {
                        focus,
                        preferences: Preferences::load(),
                        settings_open: false,
                        settings_edit: None,
                        mcp_server: None,
                        weapon_draft: None,
                        draft_edit: false,
                        attachment_picker: None,
                        texture_asset: None,
                        texture_compression: Default::default(),
                        texture_batch_mips: false,
                        texture_reduction: "50".into(),
                        texture_reduction_edit: false,
                        texture_entries: Vec::new(),
                        rpm_edit: false,
                        stat_drag: None,
                        last_backup: None,
                        save_immediately: false,
                        autosave_timer: None,
                        filter_focus: cx.focus_handle(),
                        weapon_filter: String::new(),
                        weapon_scroll: UniformListScrollHandle::new(),
                        recents: None,
                        busy: false,
                        transferring: false,
                        save_pending: false,
                        dirty_entries: Default::default(),
                        render_cache: Default::default(),
                        collapsed_weapons: [false; 2],
                        collapsed_weapon_nodes: Default::default(),
                        organise_menu: None,
                        scrub: None,
                        selected_entries: Default::default(),
                        entry_menu: None,
                        refresh_pending: false,
                        preview: None,
                        job: None,
                        project: None,
                        selected: 0,
                        components: false,
                        advanced: false,
                        open_section: None,
                        resource_candidates: Vec::new(),
                        choices_open: false,
                        replace_on_type: false,
                        menu: None,
                        drawer: None,
                        diagnostics: Vec::new(),
                        files: Default::default(),
                        export_options: BuildOptions::default(),
                        inventory_edit: None,
                        finished_export: None,
                        edit: None,
                        status: "Select a project to get started.".into(),
                    };
                    if let Some(path) = startup {
                        let folder = if path.is_dir() {
                            path.as_path()
                        } else {
                            path.parent().unwrap_or(&path)
                        };
                        editor.queue_open(folder.to_owned());
                    } else {
                        Editor::load_recents(cx);
                    }
                    if editor.preferences.mcp_enabled {
                        match mcp::LocalServer::start(editor.preferences.mcp_port) {
                            Ok(server) => editor.mcp_server = Some(server),
                            Err(error) => editor.status = format!("{error:#}"),
                        }
                    }
                    editor.start_job(cx);
                    editor
                });
                let weak = editor.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.upgrade()
                        .is_none_or(|editor| editor.update(cx, |editor, cx| editor.can_close(cx)))
                });
                editor
            },
        )
        .expect("Open vWeapons Studio window");
        #[cfg(windows)]
        windows_startup::log_startup("Application window opened.");
        cx.activate(true);
    });
    Ok(())
}
