#![cfg_attr(windows, windows_subsystem = "windows")]
use anyhow::{Context as _, Result, ensure};
use gpui::*;
use std::path::PathBuf;
use vweapons_core::{
    BuildOptions, ComponentKind, ExportGuide, MetaFile, Node, WeaponPackProject, WeaponTemplate,
};

mod diagnostics;
mod environment;
mod history;
mod icons;
mod mcp;
mod preferences;
mod project_tools;
mod updates;
mod visual;
#[cfg(windows)]
mod windows_startup;
#[cfg(all(test, windows))]
mod windows_ui;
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
mod dialogs;
#[cfg(windows)]
use dialogs::DialogWorker;

type DialogAction = Box<dyn FnOnce(&mut Editor) -> Result<()> + Send>;

enum JobResult {
    Visual(u64, visual::Visual),
    Recovered(PathBuf, WeaponPackProject, ProjectSnapshot),
    Restore(ProjectSnapshot),
    Changes(String),
    DialogCompleted(DialogAction),
    Opened(PathBuf, WeaponPackProject),
    DialogCancelled,
    Updated(ProjectSnapshot, String, bool),
    Added(ProjectSnapshot, usize, bool),
    Saved(
        vweapons_core::ExportSummary,
        std::collections::BTreeMap<String, String>,
        Vec<String>,
        bool,
        bool,
    ),
    Conflict(PathBuf, ProjectSnapshot),
    UnchangedSave,
    CheckpointSaved(bool),
    Exported(PathBuf, ExportGuide),
    Textures(Vec<vweapons_core::TextureInfo>),
    TextureBatch(String),
    Resources(Vec<PathBuf>),
}
struct RecentProject {
    thumbnail: Option<std::sync::Arc<RenderImage>>,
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
struct TextureState {
    texture_asset: Option<String>,
    texture_compression: vweapons_core::TextureCompression,
    texture_batch_mips: bool,
    texture_reduction: String,
    batch_options_open: bool,
    texture_entries: Vec<vweapons_core::TextureInfo>,
}

struct DialogState {
    settings_open: bool,
    attachment_picker: Option<(usize, usize)>,
    component_picker: Option<ComponentKind>,
    organise_menu: Option<workbench::OrganiseMenu>,
    entry_menu: Option<Point<Pixels>>,
    menu: Option<Menu>,
    drawer: Option<Drawer>,
    resource_candidates: Vec<PathBuf>,
    finished_export: Option<(PathBuf, ExportGuide)>,
}

struct SelectionState {
    selected: usize,
    components: bool,
    selected_entries: std::collections::BTreeSet<(bool, usize)>,
    weapon_filter: String,
    weapon_scroll: UniformListScrollHandle,
    collapsed_weapons: [bool; 2],
    collapsed_weapon_nodes: std::collections::BTreeSet<workbench::WeaponBranch>,
}

struct Editor {
    #[cfg(windows)]
    picker: DialogWorker,
    selection: SelectionState,
    dialogs: DialogState,
    textures: TextureState,
    focus: FocusHandle,
    detected_paths: Option<std::sync::Arc<std::sync::OnceLock<[Option<PathBuf>; 3]>>>,
    preferences: Preferences,
    preferences_dirty: bool,
    preferences_writing: bool,
    error_notice: Option<String>,
    error_timer: Option<Task<()>>,
    navigation: workbench::input::Navigation,
    input: Option<workbench::input::Session>,
    mcp_server: Option<mcp::LocalServer>,
    weapon_draft: Option<WeaponDraft>,
    preview_generation: u64,

    stat_drag: Option<workbench::StatDrag>,
    last_backup: Option<std::time::Instant>,
    save_immediately: bool,
    autosave_timer: Option<Task<()>>,
    recents: Option<Vec<RecentProject>>,
    busy: bool,
    transferring: bool,
    save_pending: bool,
    dirty_entries: std::collections::BTreeSet<(bool, usize)>,
    render_cache: workbench::RenderCache,
    scrub: Option<Scrub>,
    refresh_pending: bool,
    preview: Option<(Drawer, std::sync::Arc<Vec<workbench::PreviewLine>>, usize)>,
    progress: Option<std::sync::Arc<vweapons_core::ExportProgress>>,
    summary: vweapons_core::ExportSummary,
    updates: updates::Updates,
    visual: Option<visual::Visual>,
    displayed_images: Vec<std::sync::Arc<RenderImage>>,
    history: history::History,
    job: Option<Job>,
    project: Option<(PathBuf, ProjectSnapshot)>,
    advanced: bool,
    open_sections: std::collections::HashSet<workbench::Section>,
    panes: workbench::Panes,
    tools: workbench::Tools,
    stamp: project_tools::Stamp,

    diagnostics: Vec<String>,
    files: std::collections::BTreeMap<String, String>,
    export_options: BuildOptions,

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
                .take(8)
                .map(|folder| {
                    let (name, weapon_count) = match visual::recent_summary(&folder) {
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
                        thumbnail: visual::thumbnail(&folder),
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
        self.open_sections = workbench::Section::defaults();
        self.error_notice = None;
        self.status = format!("Opened {}", project.name);
        if let Some(file) = recent_file()
            && let Err(error) = vweapons_core::remember_project(&file, &folder, 8)
        {
            self.status = format!("{} · Recent projects: {error:#}", self.status);
        }
        self.selection.components = project.weapons.is_empty() && !project.components.is_empty();
        self.render_cache.clear();
        if let Err(error) = history::remember(&folder) {
            self.status = format!("Session recovery unavailable: {error}");
        }
        let snapshot = ProjectSnapshot(std::sync::Arc::new(project));
        self.history = Default::default();
        self.history.record(&snapshot);
        self.history.saved = Some(snapshot.clone());
        self.stamp = project_tools::stamp(&folder);
        self.tools.remember(&folder, &snapshot.name);
        self.project = Some((folder, snapshot));
        self.visual = None;
        self.summary = Default::default();
        self.dialogs.finished_export = None;
        self.export_options.inventory_items.clear();
        self.input = None;
        self.selection.selected = 0;
        self.selection.weapon_filter.clear();
        self.selection
            .weapon_scroll
            .scroll_to_item(0, ScrollStrategy::Top);
        self.dialogs.drawer = None;
        self.weapon_draft = None;
        self.dialogs.attachment_picker = None;
        self.dialogs.component_picker = None;
        self.textures.texture_asset = None;
        self.textures.texture_entries.clear();
        self.last_backup = None;
        self.selection.selected_entries.clear();
        self.dialogs.entry_menu = None;
        self.dirty_entries.clear();
        self.selection.collapsed_weapons = [false; 2];
        self.selection.collapsed_weapon_nodes.clear();
        self.dialogs.organise_menu = None;

        self.refresh_pending = true;
        self.preview = None;
        self.files.clear();
        self.diagnostics.clear();
    }

    fn create(&mut self) -> Result<()> {
        self.before_switch()?;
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
            self.job = Some(self.picker.job(job));
        }
        #[cfg(not(windows))]
        {
            self.job = Some(Box::new(job));
        }
        Ok(())
    }

    fn add_metadata(&mut self) -> Result<()> {
        ensure!(self.project.is_some(), "Open a project first");
        self.pick(
            move || {
                let dialog =
                    rfd::FileDialog::new().add_filter("Metadata or templates", &["meta", "json"]);
                #[cfg(all(test, windows))]
                let dialog = windows_ui::preset(dialog);
                dialog.pick_files()
            },
            |editor, files| {
                let expected = editor.stamp;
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
                                .add_metadata(MetaFile::detect(&vweapons_core::read_text(path)?)?);
                        }
                    }
                    updated.compile()?;
                    project_tools::check(&folder, expected)?;
                    updated.autosave(&folder, retain)?;
                    let message = "Metadata added".into();
                    Ok(JobResult::Updated(updated, message, retain > 0))
                }));
                Ok(())
            },
        )
    }

    fn link_component(&mut self, kind: ComponentKind, asset: &str) -> Result<()> {
        ensure!(
            !self.transferring && self.job.is_none(),
            "Wait for the current project operation"
        );
        self.commit_input()?;
        ensure!(!self.selection.components, "Select a weapon");
        let index = self.selection.selected;
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let component_index = project.components.len();
        let name = project.link_component(index, kind, asset)?;
        self.dialogs.component_picker = None;
        self.dirty_entries.insert((false, index));
        if project.components.len() > component_index {
            self.dirty_entries.insert((true, component_index));
        }
        self.preview = None;
        self.render_cache.clear();
        self.refresh_diagnostics();
        self.save_pending = true;
        self.status = format!("Linked {name}");
        Ok(())
    }

    fn set_default_magazine(&mut self, point: usize, component: usize) -> Result<()> {
        ensure!(
            !self.transferring && self.job.is_none(),
            "Wait for the current project operation"
        );
        self.commit_input()?;
        ensure!(!self.selection.components, "Select a weapon");
        let index = self.selection.selected;
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        project.set_default_magazine(index, point, component)?;
        self.dirty_entries.insert((false, index));
        self.preview = None;
        self.render_cache.clear();
        self.save_pending = true;
        self.status = "Default magazine updated".into();
        Ok(())
    }

    fn import_component_model(&mut self, kind: ComponentKind) -> Result<()> {
        self.commit_input()?;
        ensure!(!self.selection.components, "Select a weapon");
        let index = self.selection.selected;
        self.pick(
            || {
                rfd::FileDialog::new()
                    .add_filter("Component model", &["ydr"])
                    .pick_file()
            },
            move |editor, source| {
                let expected = editor.stamp;
                let retain = editor.backup_retention();
                let (folder, project) = editor.project.as_ref().context("Open a project first")?;
                let mut updated = project.clone();
                let folder = folder.clone();
                editor.dialogs.component_picker = None;
                editor.status = "Importing component…".into();
                editor.job = Some(Box::new(move || {
                    project_tools::check(&folder, expected)?;
                    let model = updated.add_asset(&folder, &source)?;
                    let texture = source.with_extension("ytd");
                    if texture.is_file() {
                        updated.add_asset(&folder, &texture)?;
                    }
                    let name = updated.link_component(index, kind, &model)?;
                    updated.compile()?;
                    project_tools::check(&folder, expected)?;
                    updated.autosave(&folder, retain)?;
                    Ok(JobResult::Updated(
                        updated,
                        format!("Linked {name}"),
                        retain > 0,
                    ))
                }));
                Ok(())
            },
        )
    }

    fn add_assets(&mut self) -> Result<()> {
        ensure!(self.project.is_some(), "Open a project first");
        self.pick(
            move || {
                let dialog = rfd::FileDialog::new().add_filter("Streaming assets", &["ydr", "ytd"]);
                #[cfg(all(test, windows))]
                let dialog = windows_ui::preset(dialog);
                dialog.pick_files()
            },
            |editor, files| {
                let expected = editor.stamp;
                let retain = editor.backup_retention();
                let (folder, project) = editor.project.as_mut().context("Open a project first")?;
                let mut updated = project.clone();
                let folder = folder.clone();
                editor.status = "Updating project…".into();
                editor.job = Some(Box::new(move || {
                    project_tools::check(&folder, expected)?;
                    for path in files {
                        updated.add_asset(&folder, &path)?;
                    }
                    project_tools::check(&folder, expected)?;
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
            let assets = if self.selection.components {
                project
                    .components
                    .get(self.selection.selected)
                    .map(|entry| &entry.assets)
            } else {
                project
                    .weapons
                    .get(self.selection.selected)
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
                    editor.preferences_dirty = true;
                    editor.detected_paths = None;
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
        self.before_switch()?;
        let preferences = self.preferences.clone();
        self.dialog_job(move || {
            let dialog = preferences
                .project_dialog()
                .add_filter("Studio project", &["vws", "json"]);
            #[cfg(all(test, windows))]
            let dialog = windows_ui::preset(dialog);
            let Some(path) = dialog.pick_file() else {
                return Ok(JobResult::DialogCancelled);
            };
            let folder = path.parent().context("Missing project folder")?.to_owned();
            history::open_project(folder)
        })
    }

    fn queue_open(&mut self, folder: PathBuf) {
        self.status = "Opening project…".into();
        self.job = Some(Box::new(move || history::open_project(folder)));
    }
    fn import(&mut self, replacement: bool) -> Result<()> {
        self.before_switch()?;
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
        if self.weapon_draft.is_some() && !self.dialogs.settings_open {
            return self.add_draft_files(paths.paths().to_vec());
        }
        ensure!(!self.busy, "Wait for the current project operation");
        self.commit_input()?;
        self.before_switch()?;
        let [path] = paths.paths() else {
            anyhow::bail!("Drop one project, resource folder, or replacement file")
        };
        let metadata = std::fs::metadata(path).with_context(|| {
            format!(
                "Could not access {}. If Google Drive is mounted inside a folder, use a Drive letter or a mirrored local folder.",
                path.display()
            )
        })?;
        if path.join("project.json").is_file() {
            self.queue_open(path.clone());
        } else if metadata.is_dir() {
            self.import_path(path.clone(), false)?;
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("meta"))
        {
            self.import_path(path.clone(), true)?;
        } else if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("project.json"))
            || path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vws"))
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
        self.commit_input()?;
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
                let dialog = rfd::FileDialog::new()
                    .set_title("Export to a new destination")
                    .set_file_name(name);
                #[cfg(all(test, windows))]
                let dialog = windows_ui::preset(dialog);
                dialog.save_file()
            },
            move |editor, destination| editor.queue_export(destination, zip),
        )
    }

    fn confirm_update(&mut self, path: PathBuf) -> Result<()> {
        self.pick(move ||{
            let message=format!("Replace generated content at {} with the current project and export options? A copy of the previous resource will be kept in the project’s .export-history folder.",path.display());
            let confirmed=rfd::MessageDialog::new()
                .set_title("Update managed resource")
                .set_description(message)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()==rfd::MessageDialogResult::Yes;
            confirmed.then_some(path)
        },|e,path|e.run_export(path,false,true))
    }
    fn queue_export(&mut self, destination: PathBuf, zip: bool) -> Result<()> {
        self.run_export(destination, zip, false)
    }
    fn run_export(&mut self, destination: PathBuf, zip: bool, update: bool) -> Result<()> {
        ensure!(
            !self.busy && self.job.is_none(),
            "Wait for the current operation"
        );
        self.commit_input()?;
        self.save_immediately = true;
        let (folder, project) = self.project.as_ref().context("Open a project first")?;
        let folder = folder.clone();
        let project = project.clone();
        let options = self.export_options.clone();
        let progress = std::sync::Arc::new(vweapons_core::ExportProgress::default());
        self.progress = Some(progress.clone());
        self.status = "Exporting resource…".into();
        self.job = Some(Box::new(move || {
            let guide = if zip {
                project.zip_progress(&folder, &destination, options, &progress)?
            } else {
                project.folder_progress(&folder, &destination, options, &progress, update)?
            };
            Ok(JobResult::Exported(destination, guide))
        }));
        Ok(())
    }

    fn entry(&self) -> Option<&Node> {
        let project = &self.project.as_ref()?.1;
        if self.selection.components {
            project
                .components
                .get(self.selection.selected)
                .map(|entry| &entry.info)
        } else {
            project
                .weapons
                .get(self.selection.selected)
                .map(|entry| &entry.info)
        }
    }

    fn apply_field(&mut self, indices: &[usize], attr: Option<usize>, value: &str) -> Result<()> {
        ensure!(!self.transferring, "Wait for the current resource transfer");
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let selected = (self.selection.components, self.selection.selected);
        let targets = if self.selection.selected_entries.len() > 1
            && self.selection.selected_entries.contains(&selected)
        {
            self.selection.selected_entries.clone()
        } else {
            [selected].into_iter().collect()
        };
        history::apply_fields(project, &targets, indices, attr, value)?;
        self.dirty_entries.extend(targets);
        let top_level = indices.len() == 1;
        self.preview = None;
        if top_level || !self.selection.weapon_filter.is_empty() {
            self.render_cache.clear();
        } else {
            self.render_cache.clear_inspector();
        }
        self.save_pending = true;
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
        self.preferences_dirty = true;
        if !preferences.mcp_enabled || changed || server.is_some() {
            self.mcp_server = server;
        }
        self.detected_paths = None;
        self.preferences = preferences;
        Ok(())
    }

    fn start_weapon_draft(&mut self) -> Result<()> {
        self.project
            .as_ref()
            .context("Create or open a project first")?;
        if self.weapon_draft.is_some() {
            return Ok(());
        }
        self.close_assets();
        self.weapon_draft = Some(WeaponDraft {
            archetype: Archetype::Pistol,
            base: BaseWeapon::Pistol,
            id: self.preferences.prefix.clone(),
            files: Vec::new(),
        });
        self.dialogs.drawer = None;
        Ok(())
    }

    fn add_draft_files(&mut self, files: Vec<PathBuf>) -> Result<()> {
        let draft = self
            .weapon_draft
            .as_mut()
            .context("Open the Add Weapon form first")?;
        // Validate the entire drop before changing the draft, including paired dictionaries.
        let mut next = draft.files.clone();
        let mut include = |path: PathBuf| -> Result<()> {
            if next.contains(&path) {
                return Ok(());
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .context("Invalid asset filename")?;
            ensure!(
                !next.iter().any(|existing| existing
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))),
                "Two different files are named {name}. Choose just one."
            );
            next.push(path);
            Ok(())
        };
        for file in files {
            let extension = file.extension().and_then(|ext| ext.to_str()).unwrap_or("");
            ensure!(
                file.is_file()
                    && (extension.eq_ignore_ascii_case("ydr")
                        || extension.eq_ignore_ascii_case("ytd")),
                "Choose .ydr or .ytd files. Cannot add {}",
                file.display()
            );
            if extension.eq_ignore_ascii_case("ydr") && self.preferences.pair_textures {
                let dictionary = file.with_extension("ytd");
                if dictionary.is_file() {
                    include(dictionary)?;
                }
            }
            include(file)?;
        }
        draft.files = next;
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
                let lower = stem.to_ascii_lowercase();
                (extension.eq_ignore_ascii_case("ydr")
                    && !lower.ends_with("_hi")
                    && !lower.ends_with("+hi"))
                .then_some(stem.to_owned())
            })
            .context("Choose the main .ydr model first")?;
        let expected = self.stamp;
        let retain = self.backup_retention();
        self.job = Some(Box::new(move || {
            project_tools::check(&folder, expected)?;
            let mut assets = Vec::new();
            for file in files {
                assets.push(updated.add_asset(&folder, &file)?);
            }
            updated.add_base_weapon(&id, archetype, Some(base), &model, assets)?;
            updated.compile()?;
            project_tools::check(&folder, expected)?;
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
            .textures
            .texture_reduction
            .parse::<u8>()
            .ok()
            .filter(|value| *value < 100)
            .context("Enter a reduction between 0 and 99 percent in the texture settings")?;
        let compression = self.textures.texture_compression;
        let generate_mips = self.textures.texture_batch_mips;
        let folder = folder.clone();
        // Texture operations only need the asset names, not the editable metadata.
        let mut project = WeaponPackProject::new("");
        project.assets.extend(files.iter().cloned());
        self.textures.texture_asset = None;
        self.textures.texture_entries.clear();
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
            // Avoid decoding several large dictionaries at once.
            let large = files.iter().any(|name| {
                folder
                    .join("assets")
                    .join(name)
                    .metadata()
                    .is_ok_and(|m| m.len() > 16 * 1024 * 1024)
            });
            let workers = if unique_names && !large {
                std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .min(2)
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
        let compression = self.textures.texture_compression;
        let reduction = if selection.is_some() {
            self.textures
                .texture_reduction
                .parse::<u8>()
                .ok()
                .filter(|value| *value < 100)
                .context("Enter a reduction between 0 and 99 percent")?
        } else {
            0
        };
        self.textures.texture_asset = Some(asset.clone());
        self.dialogs.drawer = None;
        if selection.is_none() {
            self.textures.batch_options_open = false;
            self.textures.texture_entries.clear();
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
                    Ok(JobResult::DialogCompleted(Box::new(move |e| {
                        let model = e.viewer().map(|v| v.path.clone());
                        e.status = format!("Replaced {name}");
                        e.refresh_pending = true;
                        if let Some(model) =
                            model.and_then(|p| p.file_name()?.to_str().map(str::to_owned))
                        {
                            e.preview_asset(model, None)?;
                        }
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }

    fn duplicate_selected_weapon(&mut self) -> Result<()> {
        ensure!(
            !self.transferring && !self.selection.components,
            "Select a weapon first"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let index = project.duplicate_weapon(self.selection.selected)?;
        self.select_entry(false, index);
        self.selection.selected_entries.clear();
        self.preview = None;
        self.dirty_entries.insert((false, index));
        self.render_cache.clear();
        self.save_pending = true;
        self.status = "Saving duplicate…".into();
        Ok(())
    }

    fn delete_selected_weapon(&mut self) -> Result<()> {
        ensure!(
            !self.transferring && !self.selection.components,
            "Select a weapon first"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let name = project
            .weapons
            .get(self.selection.selected)
            .context("Select a weapon first")?
            .info
            .field("Name");
        let name = name.to_owned();
        let selected = self.selection.selected;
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
                    !editor.selection.components && editor.selection.selected == selected,
                    "Selection changed. Delete cancelled."
                );
                let (_, project) = editor.project.as_mut().context("Open a project first")?;
                project.remove_weapon(editor.selection.selected)?;
                editor.selection.selected = editor
                    .selection
                    .selected
                    .min(project.weapons.len().saturating_sub(1));
                editor.close_assets();
                editor.selection.selected_entries.clear();
                editor.dirty_entries.clear();
                editor.input = None;
                editor.preview = None;
                editor.render_cache.clear();
                editor.save_pending = true;
                editor.status = "Saving changes…".into();
                Ok(())
            },
        )
    }
    fn set_inventory_value(&mut self, id: &str, weight: bool, text: &str) -> Result<()> {
        let (_, project) = self.project.as_ref().context("Open a project first")?;
        let weapon = project
            .weapons
            .iter()
            .find(|weapon| weapon.info.field("Name") == id)
            .context("Weapon no longer exists")?;
        let item = self
            .export_options
            .inventory_items
            .entry(id.to_owned())
            .or_insert_with(|| weapon.inventory_item());
        if weight {
            item.weight = text
                .trim()
                .parse()
                .context("Weight must be a whole number in grams")?;
        } else {
            ensure!(!text.trim().is_empty(), "Enter an inventory label");
            item.label = text.trim().into();
        }
        Ok(())
    }

    // Background previews can finish after the user changes entries or leaves the inspector.
    fn close_assets(&mut self) {
        self.preview_generation = self.preview_generation.wrapping_add(1);
        self.visual = None;
        self.textures.texture_asset = None;
        self.textures.texture_entries.clear();
        self.dialogs.attachment_picker = None;
        self.dialogs.component_picker = None;
        self.textures.batch_options_open = false;
    }

    fn select_entry(&mut self, components: bool, index: usize) {
        if (self.selection.components, self.selection.selected) != (components, index) {
            self.close_assets();
            self.preview = None;
            self.selection.components = components;
            self.selection.selected = index;
        }
    }

    fn dismiss_layer(&mut self) {
        if self.dialogs.menu.take().is_some() {
            return;
        }
        if self.dialogs.entry_menu.take().is_some() {
            self.dialogs.organise_menu = None;
            return;
        }
        if self.dialogs.settings_open {
            self.dialogs.settings_open = false;
            return;
        }
        if self.dialogs.component_picker.take().is_some()
            || self.dialogs.attachment_picker.take().is_some()
        {
            return;
        }
        if let Some(v) = self.viewer()
            && v.expanded
        {
            v.expanded = false;
            return;
        }
        if self.dialogs.drawer.take().is_some() {
            self.preview = None;
            return;
        }
        self.close_assets();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dialogs.settings_open
            && self.dialogs.menu.is_none()
            && let Some(visual::Visual::Compare(v)) = &mut self.visual
        {
            let max = v.plan.info.max_halves();
            let step = match event.keystroke.key.as_str() {
                "escape" => {
                    self.visual = None;
                    cx.notify();
                    return;
                }
                "left" => v.halves.saturating_sub(1),
                "right" => (v.halves + 1).min(max),
                "home" => 0,
                "end" => max,
                _ => return,
            };
            if step != v.halves {
                v.halves = step;
                self.refresh_resize(cx);
            }
            return;
        }
        let key = &event.keystroke;
        if (self.stat_drag.is_some() || self.scrub.is_some()) && key.key != "escape" {
            return;
        }
        if shortcut_modifier(&key.modifiers)
            && key.key == "k"
            && !self.busy
            && self.weapon_draft.is_none()
        {
            let result = self.open_commands();
            self.report(result, cx);
            return;
        }
        if self.tools.palette && key.key == "escape" {
            self.tools.palette = false;
            self.input = None;
            cx.notify();
            return;
        }
        if self.input_key(key, window, cx) {
            return;
        }
        if key.key == "escape" {
            self.dismiss_layer();
            cx.notify();
            return;
        }
        if self.dialogs.menu.is_some() || self.dialogs.entry_menu.is_some() {
            return;
        }
        if shortcut_modifier(&key.modifiers) && matches!(key.key.as_str(), "," | "comma") {
            self.dialogs.settings_open = !self.dialogs.settings_open;
            cx.notify();
            return;
        }
        if self.dialogs.settings_open {
            return;
        }
        if shortcut_modifier(&key.modifiers)
            && key.key == "f"
            && self.project.is_some()
            && self.dialogs.menu.is_none()
        {
            self.search_input(window, cx);
            return;
        }
        if matches!(key.key.as_str(), "up" | "down")
            && self.weapon_draft.is_none()
            && self.visual.is_none()
            && self.dialogs.attachment_picker.is_none()
            && !self.transferring
        {
            self.navigate_sidebar(&key.key);
            cx.notify();
            return;
        }
        let result = match key.key.as_str() {
            "z" | "y" if shortcut_modifier(&key.modifiers) => {
                self.undo(key.key == "y" || key.modifiers.shift)
            }
            "e" if shortcut_modifier(&key.modifiers) && self.project.is_some() => {
                self.dialogs.menu = Some(Menu::Export);
                self.refresh_diagnostics();
                Ok(())
            }
            "s" if shortcut_modifier(&key.modifiers) && self.project.is_some() => self.save(),
            _ => return,
        };
        self.preview = None;
        self.report(result, cx);
    }

    fn flush_preferences(&mut self, cx: &mut Context<Self>) {
        if self.preferences_writing || !std::mem::take(&mut self.preferences_dirty) {
            return;
        }
        self.preferences_writing = true;
        let prefs = self.preferences.clone();
        let save = cx.background_spawn(async move { prefs.save() });
        cx.spawn(async move |this, cx| {
            let result = save.await;
            let _ = this.update(cx, |editor, cx| {
                editor.preferences_writing = false;
                if let Err(error) = result {
                    editor.set_error(format!("Settings could not be saved: {error:#}"));
                }
                editor.flush_preferences(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        self.flush_preferences(cx);
        if self.preferences_writing {
            return false;
        }
        if let Err(error) = self.commit_input() {
            self.report(Err(error), cx);
            return false;
        }
        if self.weapon_draft.is_some() {
            self.set_error("Finish or cancel the draft before closing.".into());
            cx.notify();
            return false;
        }
        if self.save_pending {
            self.save_immediately = true;
            self.start_job(cx);
            self.status = "Saving changes before closing…".into();
            cx.notify();
            return false;
        }
        if self.busy || self.job.is_some() {
            return false;
        }
        if let Some((folder, _)) = &self.project {
            history::clear_session(folder);
        }
        true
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
        if let Some((_, project)) = &self.project {
            self.history.record(project);
        }
        let delay = self.preferences.autosave_seconds;
        let delayed = self.save_pending
            && delay != 0
            && !self.save_immediately
            && self.job.is_none()
            && !self.refresh_pending;
        let saving = if self.save_pending && !delayed {
            self.project.as_ref().map(|(_, p)| p.clone())
        } else {
            None
        };
        if delayed {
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
            let Some((_, p)) = &self.project else {
                return;
            };
            if self
                .history
                .checkpoint
                .as_ref()
                .is_some_and(|old| std::sync::Arc::ptr_eq(&p.0, &old.0))
            {
                return;
            }
            self.history.checkpoint = Some(p.clone());
            self.refresh_pending = true;
        } else {
            self.autosave_timer.take();
            self.save_immediately = false;
        }
        let job = if self.save_pending || self.refresh_pending {
            let refresh = std::mem::take(&mut self.refresh_pending);
            let save = !delayed && std::mem::take(&mut self.save_pending);
            let expected = self.stamp;
            let retain = self.backup_retention();
            let Some((folder, project)) = self.project.clone() else {
                return;
            };
            let compiled = save
                && !refresh
                && self
                    .history
                    .checkpoint
                    .as_ref()
                    .is_some_and(|old| std::sync::Arc::ptr_eq(&old.0, &project.0));
            let cached = (!refresh && !delayed).then(|| self.summary.clone());
            Box::new(move || {
                if (save || delayed)
                    && let Some(path) =
                        project_tools::protect_checkpoint(&folder, expected, &project, delayed)?
                {
                    return Ok(JobResult::Conflict(path, project));
                }
                let changed = save && project.autosave(&folder, retain)?;
                if save {
                    let _ = std::fs::remove_file(folder.join(".recovery/project.json"));
                }
                if !changed && !refresh {
                    return Ok(JobResult::UnchangedSave);
                }
                if compiled {
                    return Ok(JobResult::CheckpointSaved(changed && retain > 0));
                }
                let mut diagnostics = project.validation_warnings(&folder);
                let summary = cached
                    .map(Ok)
                    .unwrap_or_else(|| project.export_summary(&folder))
                    .unwrap_or_else(|err| {
                        diagnostics.push(err.to_string());
                        Default::default()
                    });
                diagnostics.extend(summary.issues.iter().cloned());
                let files = project.compile().unwrap_or_else(|error| {
                    diagnostics.insert(0, format!("{error:#}"));
                    Default::default()
                });
                Ok(JobResult::Saved(
                    summary,
                    files,
                    diagnostics,
                    save,
                    changed && retain > 0,
                ))
            }) as Job
        } else if let Some(job) = self.job.take() {
            self.transferring = true;
            if let Some(progress) = self.progress.clone() {
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(120))
                            .await;
                        if !this
                            .update(cx, |e, cx| {
                                if !e
                                    .progress
                                    .as_ref()
                                    .is_some_and(|p| std::sync::Arc::ptr_eq(p, &progress))
                                {
                                    return false;
                                }
                                cx.notify();
                                true
                            })
                            .unwrap_or(false)
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            job
        } else {
            return;
        };
        self.busy = true;
        let handle = cx.background_spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_| {
                Err(anyhow::anyhow!(
                    "Background operation failed. Check the diagnostic log."
                ))
            })
        });
        cx.spawn(async move |this, cx| {
            let result = handle.await;
            let _ = this.update(cx, |editor, cx| {
                editor.busy = false; if result.is_err() || saving.is_some() {editor.history.checkpoint=None;}
                if editor.transferring {
                    editor.progress = None;
                }
                editor.transferring = false;
                if let Ok(JobResult::Conflict(path, snapshot)) = &result {
                    if editor.project.as_ref().is_some_and(|(_,current)|std::sync::Arc::ptr_eq(&current.0,&snapshot.0)){
                        editor.save_pending=false;
                        editor.autosave_timer.take();
                    }
                    editor.job = None;
                    editor.progress = None;
                    editor.set_error(format!(
                        "Project changed outside Studio. Your edits were saved to {}. Reopen the project and use Restore backup to recover them.",
                        path.display()
                    ));
                    cx.notify();
                    return;
                }
                if let Some(snapshot) = saving {
                    if let Err(error) = &result {
                        editor.job = None;
                        editor.progress = None;
                        editor.save_pending = true;
                        editor.set_error(format!("Save failed. Retry with Ctrl+S. {error:#}"));
                        cx.notify();
                        return;
                    }
                    if editor
                        .error_notice
                        .as_deref()
                        .is_some_and(|msg| msg.starts_with("Save failed. Retry with Ctrl+S."))
                    {
                        editor.error_notice = None;
                    }
                    editor.stamp = editor
                        .project
                        .as_ref()
                        .and_then(|(folder, _)| project_tools::stamp(folder));
                    editor.history.saved = Some(snapshot);
                }
                match result {
                    Ok(JobResult::Visual(generation, _))
                        if generation != editor.preview_generation =>
                    {
                        editor.status = "Preview closed".into();
                    }
                    Ok(JobResult::Visual(_, view)) => {
                        editor.visual = Some(view);
                        editor.status = "Preview ready".into();
                    }
                    Ok(JobResult::Recovered(folder, saved, snapshot)) => {
                        editor.install(folder, saved);
                        let result = editor.pick(
                            || {
                                let answer = rfd::MessageDialog::new()
                                    .set_title("Recover interrupted edits")
                                    .set_description("Restore the newer recovery copy? Choose No to keep the saved project.")
                                    .set_buttons(rfd::MessageButtons::YesNo)
                                    .show();
                                (answer == rfd::MessageDialogResult::Yes).then_some(())
                            },
                            move |e, ()| {
                                if let Some((_, p)) = &mut e.project {
                                    *p = snapshot;
                                }
                                e.reset_after_history();
                                e.status = "Recovered interrupted edits. Undo to revert.".into();
                                Ok(())
                            },
                        );
                        if let Err(err) = result {
                            editor.set_error(err.to_string());
                        }
                    }
                    Ok(JobResult::Restore(project)) => {
                        if let Some((_, p)) = &mut editor.project {
                            *p = project;
                            editor.reset_after_history();
                        }
                    }
                    Ok(JobResult::Changes(text)) => {
                        editor.panes.reveal(1);
                        editor.dialogs.drawer = Some(Drawer::Changes(text.into()));
                        editor.preview = None;
                    }
                    Ok(JobResult::Saved(summary, files, diagnostics, save, backed_up)) => {
                        editor.summary = summary;
                        if backed_up {
                            editor.last_backup = Some(std::time::Instant::now());
                        }
                        if save && !editor.save_pending {
                            editor.dirty_entries.clear();
                        }
                        if !editor.selection.weapon_filter.is_empty()
                            || !editor.files.keys().eq(files.keys())
                        {
                            editor.render_cache.clear();
                        }
                        editor.files = files;
                        editor.diagnostics = diagnostics;
                        editor.preview = None;
                        if save && !editor.save_pending && editor.status.starts_with("Saving") {
                            editor.status = "Project saved".into();
                        }
                    }
                    Ok(JobResult::Conflict(..)) => unreachable!(),
                    Ok(JobResult::CheckpointSaved(backed_up))=>{
                        if backed_up {editor.last_backup=Some(std::time::Instant::now());}
                        if !editor.save_pending {
                            editor.dirty_entries.clear();
                            editor.status="Project saved".into();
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
                            editor.set_error(format!("{error:#}"));
                        }
                    }
                    Ok(JobResult::DialogCancelled) => {}
                    Ok(JobResult::Added(project, index, backed_up)) => {
                        if backed_up {
                            editor.last_backup = Some(std::time::Instant::now());
                        }
                        if let Some((folder, current)) = &mut editor.project {
                            editor.stamp = project_tools::stamp(folder);
                            editor.history.saved = Some(project.clone());
                            *current = project;
                            editor.render_cache.clear();
                        }
                        editor.select_entry(false, index);
                        editor.selection.selected_entries.clear();
                        editor.weapon_draft = None;
                        editor.refresh_pending = true;
                        editor.status = "Weapon added".into();
                    }
                    Ok(JobResult::Updated(project, message, backed_up)) => {
                        if backed_up {
                            editor.last_backup = Some(std::time::Instant::now());
                        }
                        if let Some((folder, current)) = &mut editor.project {
                            editor.stamp = project_tools::stamp(folder);
                            editor.history.saved = Some(project.clone());
                            *current = project;
                            editor.render_cache.clear();
                        }
                        editor.status = message;
                        editor.refresh_pending = true;
                    }
                    Ok(JobResult::Resources(candidates)) => {
                        editor.dialogs.resource_candidates = candidates;
                        editor.dialogs.menu = Some(Menu::Resources);
                        editor.status = "Choose a resource from the folders found.".into();
                    }
                    Ok(JobResult::TextureBatch(summary)) => {
                        editor.status = summary;
                        editor.refresh_pending = true;
                    }
                    Ok(JobResult::Textures(textures)) => {
                        if editor.textures.texture_asset.is_some() {
                            editor.textures.texture_entries = textures;
                            editor.status = "Textures ready".into();
                        } else {
                            editor.status = "Texture operation finished".into();
                        }
                        editor.refresh_pending = true;
                    }
                    Ok(JobResult::Exported(path, guide)) => {
                        editor.status = format!("Exported {}", path.display());
                        let profiles = &mut editor.preferences.profiles;
                        profiles.retain(|p| p.path != path);
                        profiles.insert(
                            0,
                            preferences::ExportProfile {
                                zip: path.is_file(),
                                path: path.clone(),
                                inventory: editor.export_options.ox_inventory,
                                names: editor.export_options.spawn_names,
                            },
                        );
                        profiles.truncate(5);
                        editor.preferences_dirty=true;
                        editor.dialogs.finished_export = Some((path, guide));
                        editor.dialogs.menu = Some(Menu::ExportFinished);
                    }
                    Err(error) => {
                        editor.set_error(format!("{error:#}"));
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
    fn set_error(&mut self, message: String) {
        diagnostics::log_error(&message);
        self.status.clone_from(&message);
        self.error_timer = None;
        self.error_notice = Some(message);
    }
    fn dismiss_error(&mut self) {
        if self.error_notice.as_ref() == Some(&self.status) {
            self.status.clear();
        }
        self.error_notice = None;
    }

    fn report(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            self.set_error(format!("{error:#}"));
        }
        self.start_job(cx);
        cx.notify();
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
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--render-worker")
    {
        return vweapons_renderer::serve();
    }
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
    {
        diagnostics::record_startup_panic();
        // GPUI initializes DirectWrite. The full diagnostic is available via --check-windows.
    }
    launch(startup)
}

fn launch(startup: Option<PathBuf>) -> Result<()> {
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
                    cx.observe_window_activation(window, |this: &mut Editor, window, cx| {
                        if !window.is_window_active() {
                            this.finish_numeric_drag(None, cx);
                        }
                        if !window.is_window_active() && this.input.is_some() {
                            let result = this.commit_input();
                            this.report(result, cx);
                        }
                    })
                    .detach();
                    let prefs = Preferences::load();
                    let mut editor = Editor {
                        focus,
                        panes: workbench::Panes::load(&prefs),
                        detected_paths: None,
                        preferences: prefs,
                        preferences_dirty: false,
                        preferences_writing: false,
                        input: None,
                        error_notice: None,
                        error_timer: None,
                        navigation: Default::default(),
                        selection: SelectionState {
                            selected: 0,
                            components: false,
                            selected_entries: Default::default(),
                            weapon_filter: String::new(),
                            weapon_scroll: UniformListScrollHandle::new(),
                            collapsed_weapons: [false; 2],
                            collapsed_weapon_nodes: Default::default(),
                        },
                        dialogs: DialogState {
                            settings_open: false,
                            attachment_picker: None,
                            component_picker: None,
                            organise_menu: None,
                            entry_menu: None,
                            menu: None,
                            drawer: None,
                            resource_candidates: Vec::new(),
                            finished_export: None,
                        },
                        textures: TextureState {
                            texture_asset: None,
                            texture_compression: Default::default(),
                            texture_batch_mips: false,
                            texture_reduction: "50".into(),
                            batch_options_open: false,
                            texture_entries: Vec::new(),
                        },
                        #[cfg(windows)]
                        picker: Default::default(),
                        mcp_server: None,
                        weapon_draft: None,
                        preview_generation: 0,

                        stat_drag: None,
                        last_backup: None,
                        save_immediately: false,
                        autosave_timer: None,
                        recents: None,
                        busy: false,
                        transferring: false,
                        save_pending: false,
                        dirty_entries: Default::default(),
                        render_cache: Default::default(),
                        scrub: None,
                        refresh_pending: false,
                        preview: None,
                        progress: None,
                        summary: Default::default(),
                        updates: Default::default(),
                        visual: None,
                        displayed_images: Vec::new(),
                        history: Default::default(),
                        job: None,
                        project: None,
                        advanced: false,
                        open_sections: workbench::Section::defaults(),
                        tools: Default::default(),
                        stamp: None,

                        diagnostics: Vec::new(),
                        files: Default::default(),
                        export_options: BuildOptions::default(),

                        status: "Select a project to get started.".into(),
                    };
                    if let Some(path) = startup {
                        let folder = if path.is_dir() {
                            path.as_path()
                        } else {
                            path.parent().unwrap_or(&path)
                        };
                        editor.queue_open(folder.to_owned());
                    } else if let Some(folder) = history::recovery() {
                        editor.queue_open(folder);
                    } else {
                        Editor::load_recents(cx);
                    }
                    if editor.preferences.mcp_enabled {
                        match mcp::LocalServer::start(editor.preferences.mcp_port) {
                            Ok(server) => editor.mcp_server = Some(server),
                            Err(error) => editor.set_error(format!("{error:#}")),
                        }
                    }
                    #[cfg(all(test, windows))]
                    windows_ui::drive(window.window_handle(), cx);
                    #[cfg(not(test))]
                    editor.check_updates(cx, false);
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
        diagnostics::log_startup("Application window opened.");
        cx.activate(true);
    });
    Ok(())
}
