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
pub struct Viewer {
    pub panel: Option<Panel>,
    pub detail: Option<usize>,
    pub clips: Arc<Vec<Vec<vweapons_renderer::Pose>>>,
    pub clip: usize,
    pub playing: bool,
    scale: f32,
    average_ms: f32,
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
impl Viewer {
    fn new(
        path: PathBuf,
        options: Options,
        report: Report,
        frame: Arc<RenderImage>,
        backend: Arc<Mutex<Backend>>,
    ) -> Self {
        Self {
            path,
            options,
            report,
            frame,
            panel: None,
            detail: None,
            clips: Default::default(),
            clip: 0,
            playing: false,
            scale: 1.,
            average_ms: 16.,
            tick: false,
            paused: Default::default(),
            start: std::time::Instant::now(),
            expanded: false,
            drag: None,
            pending: false,
            dirty: false,
            backend,
        }
    }

    pub fn textures_changed(&mut self) {
        self.options.texture_revision = self.options.texture_revision.wrapping_add(1);
        self.dirty = true;
    }

    fn clear_parts(&mut self) {
        self.options.hidden.clear();
        self.options.pick = None;
        self.detail = None;
        self.report.picked = None;
    }

    fn sync_lod(&mut self) {
        // Part indices belong to the resolved mesh, even when LOD is automatic.
        if self.options.resolved_lod(&self.report.available) != Some(self.report.lod) {
            self.clear_parts();
        }
    }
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
    session: Arc<vweapons_core::ResizeSession>,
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
        let session = v.session.clone();
        v.pending = true;
        v.error = None;
        let identity = v.before.clone();
        let (index, step, mode) = (v.plan.info.index, v.halves, v.compression);
        let task = cx.background_spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (plan, after) = session.preview(index, step, mode)?;
                let bytes = after.bytes;
                Ok::<_, anyhow::Error>((plan, image(after)?, bytes))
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
                    Ok((plan, after, bytes)) => {
                        v.after = after;
                        v.plan = plan;
                        v.bytes.1 = bytes;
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
            Ok(JobResult::Textures(
                project.apply_resize(&folder, v.plan)?,
                true,
            ))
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
                let session = Arc::new(project.resize_session(&folder, &name)?);
                let before = session.before(index)?;
                let (plan, after) = session.preview(index, halves, compression)?;
                Visual::Compare(Box::new(Comparison {
                    bytes: (before.bytes, after.bytes),
                    before: image(before)?,
                    after: image(after)?,
                    session,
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
                    size: [384, 384],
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
                let _ = save_thumbnail(&folder, &img);
                Visual::Model(Box::new(Viewer::new(
                    path,
                    options,
                    report,
                    native_image(img)?,
                    backend,
                )))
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
        v.sync_lod();
        if v.pending {
            v.dirty = true;
            return;
        }
        v.pending = true;
        let backend = v.backend.clone();
        let identity = backend.clone();
        let path = v.path.clone();
        let opts = v.options.clone();
        let picking = v.options.pick.take().is_some();
        let started = std::time::Instant::now();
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
                        // The user could still interact with the old list while rendering.
                        if v.report.lod != report.lod {
                            v.clear_parts();
                        }
                        if picking && v.options.resolved_lod(&report.available) == Some(report.lod)
                        {
                            v.detail = report.picked;
                            v.panel = Some(Panel::Meshes);
                        }
                        if v.playing && !picking {
                            let ms = started.elapsed().as_secs_f32() * 1000.;
                            v.average_ms = v.average_ms * 0.85 + ms * 0.15;
                            if v.average_ms > 20. {
                                v.scale = (v.scale - 0.05).max(0.5);
                            } else if v.average_ms < 12. {
                                v.scale = (v.scale + 0.025).min(1.);
                            }
                        } else if !v.playing {
                            v.scale = 1.;
                            v.average_ms = 16.;
                        }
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
        v.sync_lod();
        let backend = v.backend.clone();
        let path = v.path.clone();
        let mut opts = v.options.clone();
        opts.size = [3840, 2160];
        self.pick(
            || {
                let dialog = rfd::FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .set_file_name("preview.png");
                // Keep the real Save dialog, but isolate the smoke test from the
                // runner's remembered shell folder and extension preferences.
                #[cfg(all(test, windows))]
                let dialog = crate::windows_ui::preset(dialog);
                dialog.save_file()
            },
            move |editor, dest| {
                editor.job = Some(Box::new(move || {
                    let size = export_png(&dest, &backend, &path, opts)?;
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
        let active = match &self.visual {
            Some(Visual::Model(v)) => [Some(&v.frame), None],
            Some(Visual::Compare(v)) => [Some(&v.before), Some(&v.after)],
            None => [None, None],
        };
        let images = active.into_iter().flatten().chain(&self.tools.pinned);
        self.displayed_images.retain(|old| {
            let keep = images.clone().any(|new| Arc::ptr_eq(new, old));
            if !keep {
                let _ = window.drop_image(old.clone());
            }
            keep
        });
        for image in images {
            if !self
                .displayed_images
                .iter()
                .any(|old| Arc::ptr_eq(old, image))
            {
                self.displayed_images.push(image.clone());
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
                // The docked viewport is 294 logical pixels high. Avoid allocating
                // an oversized framebuffer on low-DPI screens.
                let side = (294. * window.scale_factor()).ceil().clamp(384., 1024.) as u32;
                [side, side]
            };
            let size = if v.playing || v.drag.is_some() {
                let scale = if v.playing { v.scale } else { 1.0 };
                let scale = scale.min(1280. / size[0] as f32).min(720. / size[1] as f32);
                size.map(|n| ((n as f32 * scale) as u32).max(16))
            } else {
                size
            };
            if size != v.options.size || (v.dirty && !v.pending) {
                v.dirty = false;
                v.options.size = size;
                self.redraw(cx);
            }
        }
    }
}
fn export_png(
    dest: &std::path::Path,
    backend: &Mutex<Backend>,
    path: &std::path::Path,
    mut opts: Options,
) -> Result<(usize, usize)> {
    let transparent = opts.background == 4;
    ensure!(
        !transparent || !opts.cpu,
        "Transparent export requires GPU rendering"
    );
    opts.pick = None;
    if transparent {
        opts.aa = false;
    }
    let count = 15;
    opts.size[1] /= count;
    let mut next = |index| {
        opts.strip = Some([index, count]);
        opts.transient = index + 1 == count;
        let (report, mut frame) = render(backend, path.to_owned(), opts.clone())?;
        let cpu = report.device.starts_with("CPU");
        ensure!(
            !cpu || (index == 0 && !transparent),
            "GPU unavailable during PNG export"
        );
        for pixel in frame.pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            // GPU alpha blending stores premultiplied linear RGB, PNG expects straight alpha.
            if transparent && pixel[3] > 0 && pixel[3] < 255 {
                let alpha = f32::from(pixel[3]) / 255.;
                for c in &mut pixel[..3] {
                    static LINEAR: std::sync::LazyLock<[f32; 256]> =
                        std::sync::LazyLock::new(|| {
                            std::array::from_fn(|i| {
                                let value = i as f32 / 255.;
                                if value <= 0.04045 {
                                    value / 12.92
                                } else {
                                    ((value + 0.055) / 1.055).powf(2.4)
                                }
                            })
                        });
                    let straight = (LINEAR[*c as usize] / alpha).min(1.);
                    let srgb = if straight <= 0.0031308 {
                        straight * 12.92
                    } else {
                        1.055 * straight.powf(1. / 2.4) - 0.055
                    };
                    *c = (srgb * 255.).round() as u8;
                }
            }
        }
        Ok::<_, anyhow::Error>((frame, cpu))
    };
    let (first, cpu) = next(0)?;
    let strips = if cpu { 1 } else { count };
    let size = (first.width, first.height * strips as usize);
    save_png(dest, first, strips, |i| next(i).map(|pair| pair.0))?;
    Ok(size)
}

fn save_png(
    dest: &std::path::Path,
    first: PixelsPreview,
    count: u32,
    mut next: impl FnMut(u32) -> Result<PixelsPreview>,
) -> Result<()> {
    use std::io::Write;
    ensure!(
        dest.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("png")),
        "Choose a PNG filename"
    );
    let mut file = tempfile::NamedTempFile::new_in(dest.parent().context("Missing destination")?)?;
    let mut encoder = png::Encoder::new(
        file.as_file_mut(),
        first.width as u32,
        first.height as u32 * count,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    {
        let mut stream = writer.stream_writer()?;
        stream.write_all(&first.pixels)?;
        let dimensions = (first.width, first.height);
        drop(first);
        for i in 1..count {
            let frame = next(i)?;
            ensure!(
                (frame.width, frame.height) == dimensions,
                "Frame size changed during export"
            );
            stream.write_all(&frame.pixels)?;
        }
        stream.finish()?;
    }
    writer.finish()?;
    file.persist_noclobber(dest)
        .context("Choose a new PNG filename")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Options, PixelsPreview, Report, Result, Viewer, native_image, save_png};

    #[test]
    fn automatic_lod_clears_only_the_previous_mesh_selection() -> Result<()> {
        let options = Options {
            hidden: vec![0],
            pick: Some([0., 0.]),
            zoom: 0.8,
            ..Default::default()
        };
        let report = Report {
            picked: Some(0),
            available: vec![0, 2],
            lod: 0,
            ..Default::default()
        };
        let frame = native_image(PixelsPreview {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
            bytes: 4,
        })?;
        let mut viewer = Viewer::new(
            Default::default(),
            options,
            report,
            frame,
            Default::default(),
        );
        viewer.detail = Some(0);
        viewer.sync_lod();
        assert_eq!(viewer.options.hidden, [0]);
        assert_eq!(viewer.detail, Some(0));
        viewer.options.zoom = 0.6;
        viewer.sync_lod();
        assert!(viewer.options.hidden.is_empty());
        assert_eq!(viewer.options.pick, None);
        assert_eq!(viewer.report.picked, None);
        assert_eq!(viewer.detail, None);
        Ok(())
    }

    #[test]
    fn recent_summary_detects_replacements_with_preserved_time_and_length() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("project.json");
        let cache = folder.path().join("test.summary");
        let summary = || super::cached_summary(folder.path(), &cache);
        std::fs::write(&path, r#"{"version":1,"name":"Old","weapons":[]}"#)?;
        let time = path.metadata()?.modified()?;
        assert_eq!(summary()?.0, "Old");
        assert!(cache.is_file());
        std::fs::write(&path, r#"{"version":1,"name":"New","weapons":[]}"#)?;
        std::fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(time)?;
        assert_eq!(summary()?.0, "New");
        Ok(())
    }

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
        let second = PixelsPreview {
            pixels: vec![9, 231, 78, 96],
            ..frame
        };
        save_png(&dest, frame.clone(), 1, |_| unreachable!())?;
        assert_eq!(image::open(&dest)?.to_rgba8().into_raw(), frame.pixels);
        assert!(save_png(&dest, second.clone(), 1, |_| unreachable!()).is_err());
        assert_eq!(image::open(&dest)?.to_rgba8().into_raw(), frame.pixels);
        let aborted = folder.path().join("aborted.png");
        assert!(save_png(&aborted, frame.clone(), 2, |_| anyhow::bail!("lost device")).is_err());
        assert!(!aborted.exists());
        let two = folder.path().join("two.png");
        save_png(&two, frame.clone(), 2, |index| {
            assert_eq!(index, 1);
            Ok(second.clone())
        })?;
        let decoded = image::open(two)?.into_rgba8();
        assert_eq!(decoded.dimensions(), (1, 2));
        assert_eq!(decoded.get_pixel(0, 0).0.as_slice(), frame.pixels);
        assert_eq!(decoded.get_pixel(0, 1).0.as_slice(), second.pixels);
        assert!(save_png(&dest.with_extension("ydr"), frame, 1, |_| unreachable!()).is_err());
        Ok(())
    }
}

fn texture_cache() -> Option<PathBuf> {
    Some(recent_file()?.parent()?.join("legacy-textures"))
}
#[cfg(windows)]
impl Editor {
    fn pick_codewalker_dll() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose CodeWalker.Core.dll from your trusted CodeWalker installation")
            .add_filter("CodeWalker Core", &["dll"])
            .pick_file()
    }

    pub fn import_library(&mut self) -> Result<()> {
        self.pick(
            || {
                let dll = Self::pick_codewalker_dll()?;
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
                Some((path, Self::pick_codewalker_dll()?))
            },
            move |editor, (path, dll)| {
                ensure!(
                    dll.file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case("CodeWalker.Core.dll"))
                        && path.metadata()?.len() <= 64 * 1024 * 1024,
                    "Invalid library or oversized animation"
                );
                editor.job = Some(Box::new(move || {
                    let clips = load_animation(&path, &dll, &tags)?;
                    ensure!(!clips.is_empty(), "No matching animation tracks");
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
fn load_animation(
    path: &std::path::Path,
    dll: &std::path::Path,
    tags: &str,
) -> Result<Arc<Vec<Vec<vweapons_renderer::Pose>>>> {
    type Source = (PathBuf, std::time::SystemTime, u64);
    type Clips = Arc<Vec<Vec<vweapons_renderer::Pose>>>;
    type Key = (Source, Source, String);
    static CACHE: Mutex<Option<(Key, Clips)>> = Mutex::new(None);
    let source = |path: &std::path::Path| -> Result<Source> {
        let meta = path.metadata()?;
        Ok((path.to_owned(), meta.modified()?, meta.len()))
    };
    let key = (source(path)?, source(dll)?, tags.to_string());
    if let Some((old, clips)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && old == &key
    {
        return Ok(clips.clone());
    }
    let clips = Arc::new(parse_clips(&bridge(
        dll,
        include_str!("animation.ps1"),
        &[("VWS_CLIP", path.as_os_str()), ("VWS_TAGS", tags.as_ref())],
    )?)?);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, clips.clone()));
    Ok(clips)
}
#[cfg(any(windows, test))]
fn parse_clips(mut data: &[u8]) -> Result<Vec<Vec<vweapons_renderer::Pose>>> {
    let mut clips = Vec::new();
    let mut remaining = 120_000;
    while !data.is_empty() {
        ensure!(data.len() >= 8, "Truncated animation header");
        let count = u32::from_le_bytes(data[..4].try_into()?) as usize;
        let tracks = u32::from_le_bytes(data[4..8].try_into()?) as usize;
        data = &data[8..];
        ensure!(
            (1..=3600).contains(&count)
                && (1..=3072).contains(&tracks)
                && count * tracks <= remaining
                && count * tracks * 19 <= data.len(),
            "Invalid animation dimensions"
        );
        remaining -= count * tracks;
        let (clip, rest) = data.split_at(count * tracks * 19);
        data = rest;
        let mut frames = Vec::with_capacity(count);
        for frame in clip.chunks_exact(tracks * 19) {
            let mut pose = Vec::with_capacity(tracks);
            for record in frame.as_chunks::<19>().0 {
                let values =
                    std::array::from_fn(|i| f32::from_le_bytes(record[3..].as_chunks::<4>().0[i]));
                ensure!(
                    record[2] <= 2 && values.iter().all(|v| v.is_finite()),
                    "Invalid animation sample"
                );
                pose.push((
                    u16::from_le_bytes(record[..2].try_into()?),
                    record[2],
                    values,
                ));
            }
            frames.push(pose);
        }
        clips.push(frames);
    }
    Ok(clips)
}
#[cfg(windows)]
fn bridge(
    dll: &std::path::Path,
    script: &str,
    values: &[(&str, &std::ffi::OsStr)],
) -> Result<Vec<u8>> {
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
        std::thread::sleep(Duration::from_millis(25));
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
    let mut text = Vec::new();
    out.read_to_end(&mut text)?;
    Ok(text)
}

#[cfg(test)]
mod bridge_tests {
    use super::parse_clips;

    #[test]
    fn binary_frames_are_bounded() -> anyhow::Result<()> {
        let mut sample = vec![1, 0, 0, 0, 1, 0, 0, 0, 42, 0, 1];
        for v in [0f32, 0., 0., 1.] {
            sample.extend(v.to_le_bytes());
        }
        assert_eq!(parse_clips(&sample)?[0][0][0], (42, 1, [0., 0., 0., 1.]));
        assert!(parse_clips(&sample[..26]).is_err());
        sample[0] = 0;
        assert!(parse_clips(&sample).is_err());
        assert!(parse_clips(&sample[..8]).is_err());
        Ok(())
    }

    fn clip_bytes(frames: u32, tracks: u32) -> Vec<u8> {
        let mut bytes = frames.to_le_bytes().to_vec();
        bytes.extend(tracks.to_le_bytes());
        // Supply the full payload so a truncation error cannot mask a missing limit.
        bytes.resize(8 + (frames * tracks) as usize * 19, 0);
        bytes
    }

    #[test]
    fn clip_dimensions_and_total_samples_are_bounded() -> anyhow::Result<()> {
        assert_eq!(parse_clips(&clip_bytes(3600, 1))?[0].len(), 3600);
        assert!(parse_clips(&clip_bytes(3601, 1)).is_err());
        assert!(parse_clips(&clip_bytes(1, 0)).is_err());
        assert_eq!(parse_clips(&clip_bytes(1, 3072))?[0][0].len(), 3072);
        assert!(parse_clips(&clip_bytes(1, 3073)).is_err());

        let mut data = clip_bytes(3000, 20).repeat(2);
        assert_eq!(parse_clips(&data)?.len(), 2);
        data.extend(clip_bytes(1, 1));
        assert!(parse_clips(&data).is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a GPU, trusted CodeWalker DLL (VWS_CODEWALKER), GTA V Legacy (VWS_GAME), a YCD with a root track (VWS_CLIP), VWS_TEST_EXE and VWS_TEST_STREAM with a missing Legacy map"]
    fn archive_and_animation() -> anyhow::Result<()> {
        use super::bridge;
        use anyhow::Context;
        use std::path::PathBuf;

        let var = |key: &str| {
            std::env::var_os(key)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .with_context(|| format!("Set {key} for the CodeWalker integration test"))
        };
        let dll = var("VWS_CODEWALKER")?;
        let game = var("VWS_GAME")?;
        let clip = var("VWS_CLIP")?;
        let exe = var("VWS_TEST_EXE")?;
        let stream = var("VWS_TEST_STREAM")?;
        let result = bridge(
            &dll,
            include_str!("animation.ps1"),
            &[("VWS_CLIP", clip.as_os_str()), ("VWS_TAGS", "0".as_ref())],
        )?;
        assert!(!parse_clips(&result)?.is_empty());
        let staging = tempfile::tempdir()?;
        let result = bridge(
            &dll,
            include_str!("texture_library.ps1"),
            &[
                ("VWS_GAME", game.as_os_str()),
                ("VWS_TEXTURE_CACHE", staging.path().as_os_str()),
            ],
        )?;
        let count = std::str::from_utf8(&result)?.trim().parse::<usize>()?;
        assert!(count > 0);
        vweapons_core::Mesh::index_library(staging.path())?;
        let index: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&std::fs::read(staging.path().join("textures.json"))?)?;
        let mut session = vweapons_renderer::Session::with_executable(exe);
        let mut rendered = 0;
        let mut resolved_map = None;
        for entry in walkdir::WalkDir::new(stream) {
            let entry = entry?;
            if !entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ydr"))
            {
                continue;
            }
            let mut options = vweapons_renderer::Options {
                size: [257, 240],
                ..Default::default()
            };
            let missing = if resolved_map.is_none() {
                let (local, _) = session.render(entry.path().to_owned(), options.clone())?;
                assert!(!local.device.starts_with("CPU"), "{}", local.device);
                local
                    .missing
                    .into_iter()
                    .find(|name| index.contains_key(name))
            } else {
                None
            };
            options.library = Some(staging.path().to_owned());
            let (report, _) = session.render(entry.path().to_owned(), options)?;
            assert!(
                report.missing.is_empty(),
                "{} {:?}",
                entry.path().display(),
                report.missing
            );
            assert!(!report.device.starts_with("CPU"));
            if let Some(name) = missing {
                assert!(
                    report.materials.iter().any(|m| m.maps.contains(&name)),
                    "{} lost its reference to {name}",
                    entry.path().display()
                );
                resolved_map = Some(name);
            }
            rendered += 1;
        }
        assert!(rendered > 0);
        let name = resolved_map.context(
            "VWS_TEST_STREAM must include a YDR missing a map supplied by the Legacy library",
        )?;
        eprintln!(
            "Verified {count} archived dictionaries and {rendered} GPU models with all maps resolved, including {name} from the library"
        );
        Ok(())
    }
}

pub fn recent_summary(folder: &std::path::Path) -> Result<(String, usize)> {
    let Some(path) = thumb_path(folder).map(|p| p.with_extension("summary")) else {
        return WeaponPackProject::summary(folder);
    };
    cached_summary(folder, &path)
}

fn cached_summary(folder: &std::path::Path, path: &std::path::Path) -> Result<(String, usize)> {
    let stamp = project_tools::stamp(folder);
    if stamp.is_some()
        && path.metadata().is_ok_and(|m| m.len() < 65536)
        && let Ok(bytes) = std::fs::read(path)
        && let Ok((old, summary)) =
            serde_json::from_slice::<(project_tools::Stamp, (String, usize))>(&bytes)
        && old == stamp
    {
        return Ok(summary);
    }
    let summary = WeaponPackProject::summary(folder)?;
    if let Some(parent) = path.parent()
        && stamp.is_some()
        && project_tools::stamp(folder) == stamp
        && std::fs::create_dir_all(parent).is_ok()
        && let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent)
        && serde_json::to_writer(&mut temp, &(stamp, &summary)).is_ok()
    {
        let _ = temp.persist(path);
    }
    Ok(summary)
}

fn thumb_path(folder: &std::path::Path) -> Option<PathBuf> {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(folder.as_os_str().as_encoded_bytes());
    Some(
        recent_file()?
            .with_file_name("thumbnails")
            .join(format!("{hash:x}.bgra")),
    )
}
fn save_thumbnail(folder: &std::path::Path, img: &PixelsPreview) -> Option<()> {
    let file = thumb_path(folder)?;
    let parent = file.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    let mut bytes = Vec::with_capacity(96 * 96 * 4);
    for y in 0..96 {
        for x in 0..96 {
            let at = ((y * img.height / 96) * img.width + x * img.width / 96) * 4;
            bytes.extend_from_slice(img.pixels.get(at..at + 4)?);
        }
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent).ok()?;
    std::io::Write::write_all(&mut temp, &bytes).ok()?;
    temp.persist(file).ok()?;
    Some(())
}
pub fn thumbnail(folder: &std::path::Path) -> Option<Arc<RenderImage>> {
    let mut file = std::fs::File::open(thumb_path(folder)?).ok()?;
    let mut pixels = vec![0; 96 * 96 * 4];
    std::io::Read::read_exact(&mut file, &mut pixels).ok()?;
    native_image(PixelsPreview {
        width: 96,
        height: 96,
        bytes: pixels.len(),
        pixels,
    })
    .ok()
}
