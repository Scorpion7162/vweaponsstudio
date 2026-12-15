use super::*;
use std::sync::Arc;
use std::sync::Mutex;
use vweapons_core::PixelsPreview;
use vweapons_renderer::{Options, Report};
#[derive(Default)]
struct Backend {
    worker: vweapons_renderer::Session,
    #[cfg(test)]
    local: vweapons_renderer::Engine,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Appearance,
    Meshes,
    Animation,
    Performance,
}
#[derive(Clone)]
pub struct Viewer {
    pub panel: Option<Panel>,
    pub detail: Option<usize>,
    pub clips: Vec<Vec<vweapons_renderer::Pose>>,
    pub clip: usize,
    pub playing: bool,
    pub tick: bool,
    pub paused: std::time::Duration,
    pub start: std::time::Instant,
    pub path: PathBuf,
    pub options: Options,
    pub report: Report,
    pub frame: Arc<RenderImage>,
    pub expanded: bool,
    pub drag: Option<(MouseButton, Point<Pixels>)>,
    pub pending: bool,
    pub dirty: bool,
    backend: Arc<Mutex<Backend>>,
}
fn render(backend: &Mutex<Backend>, path: PathBuf, o: Options) -> Result<(Report, PixelsPreview)> {
    let mut b = backend
        .lock()
        .map_err(|_| anyhow::anyhow!("Preview session stopped"))?;
    #[cfg(test)]
    if std::env::var_os("VWS_TEST_EXE").is_none() {
        return b.local.render(path, &o);
    }
    b.worker.render(path, o)
}

pub enum Visual {
    Model(Box<Viewer>),
    Compare(Box<Comparison>),
}
use vweapons_core::{TextureCompression, TextureResize};

pub struct Comparison {
    pub before: Arc<RenderImage>,
    pub after: Arc<RenderImage>,
    pub plan: TextureResize,
    pub halves: u8,
    pub compression: TextureCompression,
    pub bytes: (usize, usize),
    pub drag: Option<Bounds<Pixels>>,
    pub pending: bool,
    pub error: Option<String>,
    asset: String,
}

fn image(mut raw: PixelsPreview) -> Result<Arc<RenderImage>> {
    for p in raw.pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    native_image(raw)
}
fn native_image(raw: PixelsPreview) -> Result<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(raw.width as u32, raw.height as u32, raw.pixels)
        .context("Invalid preview dimensions")?;
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

impl Editor {
    pub fn slide_resize(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(Visual::Compare(v)) = &mut self.visual else {
            return;
        };
        let Some(bounds) = v.drag else { return };
        let fraction = ((x - bounds.origin.x - px(8.)) / (bounds.size.width - px(16.)).max(px(1.)))
            .clamp(0., 1.);
        let step = (fraction * v.plan.info.max_halves() as f32).round() as u8;
        if step != v.halves {
            v.halves = step;
            self.refresh_resize(cx);
        }
    }

    pub fn refresh_resize(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(Visual::Compare(v)) = &mut self.visual else {
            return;
        };
        if v.pending {
            return;
        }
        let Some((folder, project)) = self.project.clone() else {
            return;
        };
        v.pending = true;
        v.error = None;
        let identity = v.before.clone();
        let (asset, index, step, mode) =
            (v.asset.clone(), v.plan.info.index, v.halves, v.compression);
        let task = cx.background_spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (plan, before, after) =
                    project.preview_resize(&folder, &asset, index, step, mode)?;
                let bytes = (before.bytes, after.bytes);
                Ok::<_, anyhow::Error>((plan, image(before)?, image(after)?, bytes))
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Texture preview failed")))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |editor, cx| {
                let Some(Visual::Compare(v)) = &mut editor.visual else {
                    return;
                };
                if !Arc::ptr_eq(&identity, &v.before) {
                    return;
                }
                v.pending = false;
                if (step, mode) != (v.halves, v.compression) {
                    editor.refresh_resize(cx);
                    return;
                }
                match result {
                    Ok((plan, before, after, bytes)) => {
                        v.before = before;
                        v.after = after;
                        v.plan = plan;
                        v.bytes = bytes;
                    }
                    Err(err) => v.error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_resize(&mut self) -> Result<()> {
        ensure!(
            !self.busy && self.job.is_none(),
            "Wait for the current operation"
        );
        let (folder, project) = self.project.clone().context("Open a project first")?;
        let Some(Visual::Compare(v)) = &self.visual else {
            return Ok(());
        };
        ensure!(!v.pending && v.error.is_none(), "Wait for the preview");
        let Some(Visual::Compare(v)) = self.visual.take() else {
            return Ok(());
        };
        self.status = "Saving texture…".into();
        self.job = Some(Box::new(move || {
            Ok(JobResult::Textures(project.apply_resize(&folder, v.plan)?))
        }));
        Ok(())
    }

    pub fn preview_asset(&mut self, name: String, texture: Option<usize>) -> Result<()> {
        ensure!(
            !self.busy && self.job.is_none(),
            "Wait for the current operation"
        );
        let (folder, project) = self.project.clone().context("Open a project first")?;
        let max_halves = texture
            .and_then(|i| self.textures.texture_entries.get(i))
            .map_or(0, |t| t.max_halves());
        self.dialogs.drawer = None;
        self.visual = None;
        let generation = self.preview_generation;
        self.status = "Preparing preview…".into();
        self.job = Some(Box::new(move || {
            let view = if let Some(index) = texture {
                let halves = u8::from(max_halves > 0);
                let compression = TextureCompression::Keep;
                let (plan, before, after) =
                    project.preview_resize(&folder, &name, index, halves, compression)?;
                Visual::Compare(Box::new(Comparison {
                    bytes: (before.bytes, after.bytes),
                    before: image(before)?,
                    after: image(after)?,
                    asset: name,
                    plan,
                    halves,
                    compression,
                    drag: None,
                    pending: false,
                    error: None,
                }))
            } else {
                let path = project.drawable_path(&folder, &name)?;
                let options = Options {
                    bgra: true,
                    dictionary: project.preview_dictionary(&name),
                    library: texture_cache().filter(|d| d.is_dir()),
                    ..Default::default()
                };
                let backend = Arc::new(Mutex::new(Backend::default()));
                #[cfg(test)]
                if let Some(exe) = std::env::var_os("VWS_TEST_EXE") {
                    backend.lock().unwrap().worker =
                        vweapons_renderer::Session::with_executable(exe.into());
                }
                let (report, img) = render(&backend, path.clone(), options.clone())?;
                Visual::Model(Box::new(Viewer {
                    path,
                    options,
                    report,
                    frame: native_image(img)?,
                    panel: None,
                    detail: None,
                    clips: vec![],
                    clip: 0,
                    playing: false,
                    tick: false,
                    paused: Default::default(),
                    start: std::time::Instant::now(),
                    expanded: false,
                    drag: None,
                    pending: false,
                    dirty: false,
                    backend,
                }))
            };
            Ok(JobResult::Visual(generation, view))
        }));
        Ok(())
    }

    pub fn viewer(&mut self) -> Option<&mut Viewer> {
        if let Some(Visual::Model(v)) = &mut self.visual {
            Some(v)
        } else {
            None
        }
    }
    pub fn redraw(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.viewer() else { return };
        if v.pending {
            v.dirty = true;
            return;
        }
        v.pending = true;
        let backend = v.backend.clone();
        let identity = backend.clone();
        let path = v.path.clone();
        let opts = v.options.clone();
        let task = cx.background_spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (report, img) = render(&backend, path, opts)?;
                Ok::<_, anyhow::Error>((report, native_image(img)?))
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Preview failed")))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |editor, cx| {
                let Some(v) = editor.viewer() else { return };
                if !Arc::ptr_eq(&identity, &v.backend) {
                    return;
                }
                v.pending = false;
                let dirty = std::mem::take(&mut v.dirty);
                match result {
                    Ok((report, img)) => {
                        v.report = report;
                        v.frame = img;
                    }
                    Err(err) => {
                        v.playing = false;
                        editor.set_error(format!("{err:#}"));
                    }
                }
                if dirty {
                    editor.redraw(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn screenshot(&mut self) -> Result<()> {
        let v = self.viewer().context("Open a model")?;
        let backend = v.backend.clone();
        let path = v.path.clone();
        let mut opts = v.options.clone();
        opts.size = [3840, 2160];
        opts.transient = true;
        self.pick(
            || {
                let dialog = rfd::FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .set_file_name("preview.png");
                // Keep the real Save dialog, but isolate the smoke test from the
                // runner's remembered shell folder and extension preferences.
                #[cfg(all(test, windows))]
                let dialog = dialog.set_directory(std::env::current_dir().ok()?);
                dialog.save_file()
            },
            move |editor, dest| {
                editor.job = Some(Box::new(move || {
                    let (_, mut frame) = render(&backend, path, opts)?;
                    for pixel in frame.pixels.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                    }
                    let size = (frame.width, frame.height);
                    save_png(&dest, frame)?;
                    Ok(JobResult::DialogCompleted(Box::new(move |editor| {
                        editor.status =
                            format!("Saved {} × {} PNG · {}", size.0, size.1, dest.display());
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }
    pub(super) fn model_visible(&self) -> bool {
        !self.dialogs.settings_open
            && matches!(&self.visual,Some(Visual::Model(v)) if v.expanded ||
            (self.panes.width[1]>0. && self.dialogs.drawer.is_none() && self.weapon_draft.is_none()))
    }

    pub fn sync_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.model_visible();
        if visible
            && let Some(v) = self.viewer()
            && v.playing
            && !v.tick
            && !v.clips.is_empty()
        {
            v.tick = true;
            let identity = Arc::downgrade(&v.backend);
            cx.spawn(async move |this, cx| {
                // Pace independently of render time. Slow devices skip ticks instead of building a queue.
                let period = std::time::Duration::from_nanos(16_666_667);
                let mut next = std::time::Instant::now();
                loop {
                    let keep = this
                        .update(cx, |editor, cx| {
                            let visible = editor.model_visible();
                            let Some(v) = editor.viewer() else {
                                return false;
                            };
                            if !identity.ptr_eq(&Arc::downgrade(&v.backend)) {
                                return false;
                            }
                            if !visible {
                                v.tick = false;
                                return false;
                            }
                            if !v.playing || v.report.device.starts_with("CPU") {
                                v.tick = false;
                                v.playing = false;
                                return false;
                            }
                            if !v.pending {
                                v.options.pose = vweapons_renderer::sample_pose(
                                    &v.clips[v.clip],
                                    v.start.elapsed(),
                                );
                                editor.redraw(cx);
                            }
                            true
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                    next += period;
                    if next <= std::time::Instant::now() {
                        next = std::time::Instant::now() + period;
                    }
                    cx.background_executor()
                        .timer(next.saturating_duration_since(std::time::Instant::now()))
                        .await;
                }
            })
            .detach();
        }
        // GPUI keeps each RenderImage in the sprite atlas until explicitly removed.
        let images = match &self.visual {
            Some(Visual::Model(v)) => vec![v.frame.clone()],
            Some(Visual::Compare(v)) => vec![v.before.clone(), v.after.clone()],
            None => Vec::new(),
        };
        for old in std::mem::replace(&mut self.displayed_images, images) {
            if !self
                .displayed_images
                .iter()
                .any(|new| Arc::ptr_eq(new, &old))
            {
                let _ = window.drop_image(old);
            }
        }
        if visible && let Some(v) = self.viewer() {
            let size = if v.expanded {
                let viewport = window.viewport_size();
                let width = (f32::from(viewport.width) - 320.).max(128.);
                let height = (f32::from(viewport.height) - 104.).max(128.);
                let scale = window.scale_factor().min(3840. / width).min(2160. / height);
                [
                    (width * scale).round().clamp(16., 3840.) as u32,
                    (height * scale).round().clamp(16., 2160.) as u32,
                ]
            } else {
                [768, 768]
            };
            if size != v.options.size {
                v.options.size = size;
                self.redraw(cx);
            }
        }
    }
}
fn save_png(dest: &std::path::Path, frame: PixelsPreview) -> Result<()> {
    use image::ImageEncoder;
    ensure!(
        dest.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("png")),
        "Choose a PNG filename"
    );
    let mut file = tempfile::NamedTempFile::new_in(dest.parent().context("Missing destination")?)?;
    image::codecs::png::PngEncoder::new(file.as_file_mut()).write_image(
        &frame.pixels,
        frame.width as _,
        frame.height as _,
        image::ExtendedColorType::Rgba8,
    )?;
    file.persist_noclobber(dest)
        .context("Choose a new PNG filename")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{PixelsPreview, Result, save_png};

    #[test]
    fn png_roundtrip() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let dest = folder.path().join("frame.png");
        let frame = PixelsPreview {
            width: 1,
            height: 1,
            bytes: 4,
            pixels: vec![125, 16, 32, 255],
        };
        save_png(&dest, frame.clone())?;
        assert_eq!(image::open(&dest)?.to_rgba8().into_raw(), frame.pixels);
        assert!(save_png(&dest, frame.clone()).is_err());
        assert!(save_png(&dest.with_extension("ydr"), frame).is_err());
        Ok(())
    }
}

fn texture_cache() -> Option<PathBuf> {
    Some(recent_file()?.parent()?.join("legacy-textures"))
}
#[cfg(windows)]
impl Editor {
    pub fn import_library(&mut self) -> Result<()> {
        self.pick(
            || {
                let dll = rfd::FileDialog::new()
                    .set_title(
                        "Choose CodeWalker.Core.dll from your trusted CodeWalker installation",
                    )
                    .add_filter("CodeWalker Core", &["dll"])
                    .pick_file()?;
                let game = rfd::FileDialog::new()
                    .set_title("Choose the GTA V Legacy folder containing GTA5.exe")
                    .pick_folder()?;
                Some((dll, game))
            },
            |editor, (dll, game)| {
                ensure!(
                    dll.file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case("CodeWalker.Core.dll"))
                        && game.join("GTA5.exe").is_file(),
                    "Choose CodeWalker.Core.dll and a GTA V Legacy folder"
                );
                editor.status = "Reading Legacy texture dictionaries…".into();
                editor.job = Some(Box::new(move || {
                    let dest = texture_cache().context("Missing application data directory")?;
                    let parent = dest.parent().context("Missing cache parent")?;
                    std::fs::create_dir_all(parent)?;
                    let staging = tempfile::tempdir_in(parent)?;
                    bridge(
                        &dll,
                        include_str!("texture_library.ps1"),
                        &[
                            ("VWS_GAME", game.as_os_str()),
                            ("VWS_TEXTURE_CACHE", staging.path().as_os_str()),
                        ],
                    )?;
                    let count = std::fs::read_dir(staging.path())?.count();
                    ensure!(count > 0, "No dictionaries found");
                    vweapons_core::Mesh::index_library(staging.path())?;
                    let backup = tempfile::tempdir_in(parent)?;
                    let previous = backup.path().join("previous");
                    if dest.exists() {
                        std::fs::rename(&dest, &previous)?;
                    }
                    if let Err(err) = std::fs::rename(staging.path(), &dest) {
                        if previous.exists() && std::fs::rename(&previous, &dest).is_err() {
                            let _ = backup.keep();
                        }
                        return Err(err.into());
                    }
                    Ok(JobResult::DialogCompleted(Box::new(move |editor| {
                        editor.status = format!("Imported {count} Legacy texture dictionaries");
                        if let Some(v) = editor.viewer() {
                            let name = v
                                .path
                                .file_name()
                                .context("Missing model")?
                                .to_string_lossy()
                                .into_owned();
                            editor.preview_asset(name, None)?;
                        }
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }
}

#[cfg(windows)]
impl Editor {
    pub fn load_clip(&mut self) -> Result<()> {
        let v = self.viewer().context("Open a model")?;
        let owner = Arc::downgrade(&v.backend);
        let tags = v
            .report
            .bone_tags
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",");
        self.pick(
            || {
                let path = rfd::FileDialog::new()
                    .add_filter("Animation", &["ycd"])
                    .pick_file()?;
                let dll = rfd::FileDialog::new()
                    .set_title(
                        "Choose CodeWalker.Core.dll from your trusted CodeWalker installation",
                    )
                    .add_filter("CodeWalker Core", &["dll"])
                    .pick_file()?;
                Some((path, dll))
            },
            move |editor, (path, dll)| {
                ensure!(
                    dll.file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case("CodeWalker.Core.dll"))
                        && path.metadata()?.len() <= 64 * 1024 * 1024,
                    "Invalid library or oversized animation"
                );
                editor.job = Some(Box::new(move || {
                    let clips = bridge(
                        &dll,
                        include_str!("animation.ps1"),
                        &[("VWS_CLIP", path.as_os_str()), ("VWS_TAGS", tags.as_ref())],
                    )?
                    .lines()
                    .map(serde_json::from_str)
                    .collect::<serde_json::Result<Vec<Vec<vweapons_renderer::Pose>>>>()?;
                    ensure!(
                        !clips.is_empty() && clips.iter().all(|c| !c.is_empty()),
                        "No matching animation tracks"
                    );
                    Ok(JobResult::DialogCompleted(Box::new(move |editor| {
                        let v = editor.viewer().context("Preview closed")?;
                        ensure!(owner.ptr_eq(&Arc::downgrade(&v.backend)), "Preview changed");
                        v.clips = clips;
                        v.clip = 0;
                        v.start = std::time::Instant::now();
                        v.playing = true;
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }
}

#[cfg(windows)]
fn bridge(
    dll: &std::path::Path,
    script: &str,
    values: &[(&str, &std::ffi::OsStr)],
) -> Result<String> {
    use std::io::{Read, Seek};
    use std::time::{Duration, Instant};
    let mut out = tempfile::tempfile()?;
    let mut err = tempfile::tempfile()?;
    let mut cmd = updates::system(r"WindowsPowerShell\v1.0\powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("VWS_CODEWALKER", dll);
    for &(key, value) in values {
        cmd.env(key, value);
    }
    let mut child = cmd
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(300) || out.metadata()?.len() > 32 * 1024 * 1024 {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("CodeWalker operation exceeded the time or output limit");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if !status.success() {
        err.rewind()?;
        let mut msg = vec![];
        err.take(512).read_to_end(&mut msg)?;
        anyhow::bail!(
            "CodeWalker import failed. {}",
            String::from_utf8_lossy(&msg)
        );
    }
    ensure!(
        out.metadata()?.len() <= 32 * 1024 * 1024,
        "Animation data too large"
    );
    out.rewind()?;
    let mut text = String::new();
    out.read_to_string(&mut text)?;
    Ok(text)
}

#[cfg(all(test, windows))]
mod bridge_tests {
    use super::bridge;
    use anyhow::{Context, Result};
    use std::path::PathBuf;
    #[test]
    #[ignore = "requires CodeWalker, Legacy, a YCD and a local stream"]
    fn archive_and_animation() -> Result<()> {
        let var = |key: &str| {
            std::env::var_os(key)
                .map(PathBuf::from)
                .context("Missing integration fixture")
        };
        let dll = var("VWS_CODEWALKER")?;
        let game = var("VWS_GAME")?;
        let clip = var("VWS_CLIP")?;
        let result = bridge(
            &dll,
            include_str!("animation.ps1"),
            &[("VWS_CLIP", clip.as_os_str()), ("VWS_TAGS", "0".as_ref())],
        )?;
        let frames: Vec<Vec<(u16, u8, [f32; 4])>> =
            serde_json::from_str(result.lines().next().context("No animation")?)?;
        assert!(!frames.is_empty());
        let staging = tempfile::tempdir()?;
        let result = bridge(
            &dll,
            include_str!("texture_library.ps1"),
            &[
                ("VWS_GAME", game.as_os_str()),
                ("VWS_TEXTURE_CACHE", staging.path().as_os_str()),
            ],
        )?;
        let count = result.trim().parse::<usize>()?;
        assert!(count > 0);
        vweapons_core::Mesh::index_library(staging.path())?;
        let mut session = vweapons_renderer::Session::with_executable(var("VWS_TEST_EXE")?);
        let mut rendered = 0;
        for entry in walkdir::WalkDir::new(var("VWS_TEST_STREAM")?) {
            let entry = entry?;
            if !entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ydr"))
            {
                continue;
            }
            let options = vweapons_renderer::Options {
                library: Some(staging.path().to_owned()),
                size: [257, 240],
                ..Default::default()
            };
            let (report, _) = session.render(entry.path().to_owned(), options)?;
            assert!(
                report.missing.is_empty(),
                "{} {:?}",
                entry.path().display(),
                report.missing
            );
            assert!(!report.device.starts_with("CPU"));
            rendered += 1;
        }
        assert!(rendered > 0);
        eprintln!(
            "Verified {count} archived dictionaries and {rendered} GPU models with all maps resolved"
        );
        Ok(())
    }
}
