mod gpu;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
};
use vweapons_core::{Material, Mesh, Part, PixelsPreview};

pub type Pose = Vec<(u16, u8, [f32; 4])>;

/// Interpolate the 30 Hz source tracks on the playback clock.
pub fn sample_pose(frames: &[Pose], elapsed: std::time::Duration) -> Pose {
    if frames.is_empty() {
        return vec![];
    }
    let time = elapsed.as_secs_f64() * 30.;
    let i = time as usize % frames.len();
    let mut pose = frames[i].clone();
    let Some(next) = frames.get(i + 1) else {
        return pose;
    };
    let t = time.fract() as f32;
    for ((tag, track, a), (other, kind, b)) in pose.iter_mut().zip(next) {
        if *tag != *other || *track != *kind {
            continue;
        }
        if *track == 1 {
            let qa = glam::Quat::from_array(*a);
            let qb = glam::Quat::from_array(*b);
            if qa.length_squared() > 1e-8 && qb.length_squared() > 1e-8 {
                *a = qa.normalize().slerp(qb.normalize(), t).to_array();
            }
        } else {
            for k in 0..4 {
                a[k] += (b[k] - a[k]) * t;
            }
        }
    }
    pose
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub pose: Pose,
    pub dictionary: Option<String>,
    pub library: Option<PathBuf>,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub size: [u32; 2],
    pub preset: usize,
    pub pick: Option<[f32; 2]>,
    pub azimuth: u8,
    pub intensity: u8,
    pub background: usize,
    pub shadows: bool,
    pub aa: bool,
    pub wire: bool,
    pub channel: u32,
    pub highlight: bool,
    pub hidden: Vec<usize>,
    pub lod: Option<usize>,
    pub mb: usize,
    pub cpu: bool,
    pub transient: bool,
    /// Zero-based vertical strip and count, for bounded-memory offscreen rendering.
    pub strip: Option<[u32; 2]>,
    pub environment: Option<[[f32; 4]; 9]>,
    pub bgra: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            pose: vec![],
            dictionary: None,
            library: None,
            yaw: 0.,
            pitch: 0.2,
            zoom: 1.,
            pan: [0.; 2],
            size: [768, 768],
            preset: 0,
            pick: None,
            azimuth: 0,
            intensity: 100,
            background: 0,
            shadows: true,
            aa: true,
            wire: false,
            channel: 0,
            highlight: false,
            hidden: vec![],
            lod: None,
            mb: 512,
            cpu: false,
            transient: false,
            strip: None,
            environment: None,
            bgra: false,
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Report {
    #[serde(default)]
    pub picked: Option<usize>,
    pub bone_tags: Vec<u16>,
    pub device: String,
    pub vertices: usize,
    pub triangles: usize,
    pub materials: Vec<Material>,
    pub parts: Vec<Part>,
    pub available: Vec<usize>,
    pub lod: usize,
    pub missing: Vec<String>,
    pub memory: usize,
    pub size: [u32; 2],
    pub samples: u32,
}
pub type Frame = (Report, PixelsPreview);
#[derive(PartialEq)]
struct SceneKey {
    path: PathBuf,
    bytes: u64,
    modified: Option<std::time::SystemTime>,
    budget_mb: usize,
    max_side: usize,
    dictionary: Option<String>,
    library: Option<PathBuf>,
}
impl SceneKey {
    fn load(&self, lod: usize) -> Result<Mesh> {
        Mesh::load_for_viewport(
            &self.path,
            lod,
            self.budget_mb * 1024 * 1024 / 2,
            self.dictionary.as_deref(),
            self.library.as_deref(),
            self.max_side,
        )
    }
}
#[derive(Default)]
pub struct Engine {
    scene: Option<(SceneKey, Mesh)>,
    gpu: Option<gpu::Gpu>,
}
enum Readback {
    Mapped(wgpu::Buffer, usize),
    Cpu(Vec<u8>),
}
impl Readback {
    fn write(&self, width: usize, out: &mut impl Write) -> Result<()> {
        match self {
            Self::Cpu(bytes) => out.write_all(bytes)?,
            Self::Mapped(buffer, stride) => {
                let bytes = buffer.slice(..).get_mapped_range();
                if width * 4 == *stride {
                    out.write_all(&bytes)?;
                } else {
                    let mut writer = std::io::BufWriter::with_capacity(256 * 1024, out);
                    for row in bytes.chunks_exact(*stride) {
                        writer.write_all(&row[..width * 4])?;
                    }
                    writer.flush()?;
                }
            }
        }
        Ok(())
    }
}
impl Drop for Readback {
    fn drop(&mut self) {
        if let Self::Mapped(buffer, _) = self {
            buffer.unmap();
        }
    }
}
impl Engine {
    pub fn render(&mut self, path: PathBuf, o: &Options) -> Result<Frame> {
        let (info, readback) = self.prepare(path, o)?;
        let [width, height] = info.size.map(|v| v as usize);
        let mut pixels = Vec::with_capacity(width * height * 4);
        readback.write(width, &mut pixels)?;
        Ok((
            info,
            PixelsPreview {
                width,
                height,
                pixels,
                bytes: 0,
            },
        ))
    }
    fn prepare(&mut self, path: PathBuf, o: &Options) -> Result<(Report, Readback)> {
        let [w, h] = o.size;
        ensure!(
            (16..=3840).contains(&w)
                && (16..=3840).contains(&h)
                && w * h <= 3840 * 2160
                && (128..=1024).contains(&o.mb)
                && [o.yaw, o.pitch, o.zoom, o.pan[0], o.pan[1]]
                    .iter()
                    .all(|v| v.is_finite() && v.abs() < 1e6)
                && (0.3..=4.).contains(&o.zoom),
            "Invalid viewer options"
        );
        if let Some([index, count]) = o.strip {
            ensure!(
                index < count && count <= 128 && h * count <= 2160,
                "Invalid export strip"
            );
        }
        let lod = o.lod.unwrap_or(if o.zoom < 0.45 {
            3
        } else if o.zoom < 0.65 {
            2
        } else if o.zoom < 0.9 {
            1
        } else {
            0
        });
        ensure!(
            lod < 4 && o.hidden.len() <= 2048 && o.pose.len() <= 3072,
            "Invalid detail or visibility selection"
        );
        // A replacement can reuse the same path while the worker is still running.
        let source = path.metadata().context("Reading model metadata")?;
        let key = SceneKey {
            path,
            bytes: source.len(),
            modified: source.modified().ok(),
            budget_mb: o.mb,
            // Keep the texture tier stable across zoom, viewport resize, playback, and export strips.
            max_side: if o.mb >= 256 { 4096 } else { 2048 },
            dictionary: o.dictionary.clone(),
            library: o.library.clone(),
        };
        if self.scene.as_ref().is_none_or(|(old, m)| {
            old != &key || m.available.iter().min_by_key(|i| i.abs_diff(lod)) != Some(&m.lod)
        }) {
            self.scene = None;
            if let Some(g) = &mut self.gpu {
                g.scene = None;
            }
            let mesh = key.load(lod)?;
            self.scene = Some((key, mesh));
        }
        let (source, mesh) = self.scene.as_mut().unwrap();
        // After upload only the map names and dimensions are needed for the next draw.
        // Decode again when switching devices, output formats or falling back to CPU.
        let released = mesh.textures.values().any(|t| t.pixels.is_empty());
        let new_gpu = self
            .gpu
            .as_ref()
            .is_none_or(|g| (g.color == wgpu::TextureFormat::Bgra8UnormSrgb) != o.bgra);
        if released && (o.cpu || new_gpu) {
            *mesh = source.load(lod)?;
        }

        let mut info = Report {
            bone_tags: mesh.bones.iter().map(|b| b.tag).collect(),
            vertices: mesh.vertices.len(),
            triangles: mesh.triangles.len(),
            materials: mesh.materials.clone(),
            parts: mesh.parts.clone(),
            available: mesh.available.clone(),
            lod: mesh.lod,
            size: o.size,
            ..Default::default()
        };
        info.missing = mesh
            .materials
            .iter()
            .flat_map(|m| &m.maps)
            .filter(|s| !s.is_empty() && !mesh.textures.contains_key(*s))
            .cloned()
            .collect();
        info.missing.sort();
        info.missing.dedup();
        if !o.cpu {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<_> {
                if self
                    .gpu
                    .as_ref()
                    .is_none_or(|g| (g.color == wgpu::TextureFormat::Bgra8UnormSrgb) != o.bgra)
                {
                    self.gpu = Some(gpu::Gpu::new(o.bgra)?);
                }
                self.gpu.as_mut().unwrap().draw(mesh, o, &mut info)
            }));
            match result {
                Ok(Ok(readback)) => {
                    if !released || new_gpu {
                        for image in mesh.textures.values_mut() {
                            image.pixels = Vec::new();
                        }
                    }
                    return Ok((info, readback));
                }
                other => {
                    self.gpu = None;
                    if released && !new_gpu {
                        *mesh = source.load(lod)?;
                    }
                    info.device = format!(
                        "CPU fallback • {}",
                        match other {
                            Ok(Err(e)) => e.to_string(),
                            _ => "GPU error".into(),
                        }
                    );
                }
            }
        } else {
            self.gpu = None;
            info.device = "CPU".into();
        }
        let mut frame = mesh.render_visible(o.yaw, o.pitch, o.zoom, &o.hidden, o.pan)?;
        info.size = [384, 384];
        info.memory = 0;
        info.samples = 1;
        if o.bgra {
            for p in frame.pixels.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
        }
        Ok((info, Readback::Cpu(frame.pixels)))
    }
}

type Request = (PathBuf, Options);
type Response = std::result::Result<Report, String>;
pub fn serve() -> Result<()> {
    let mut engine = Engine::default();
    let mut out = std::io::stdout().lock();
    let mut input = std::io::stdin().lock();
    loop {
        let mut line = String::new();
        if input.by_ref().take(1 << 20).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let (path, o): Request = serde_json::from_str(&line)?;
        let result = engine.prepare(path, &o);
        let header: std::result::Result<&Report, String> =
            result.as_ref().map(|f| &f.0).map_err(|e| format!("{e:#}"));
        writeln!(out, "{}", serde_json::to_string(&header)?)?;
        if let Ok((info, readback)) = result {
            readback.write(info.size[0] as usize, &mut out)?;
        }
        out.flush()?;
    }
}

// Keep the driver and untrusted binary decoding outside the editor process.
pub struct Worker {
    child: Child,
    send: mpsc::Sender<Request>,
    recv: mpsc::Receiver<Result<Frame>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    fn start(exe: &std::path::Path) -> Result<Self> {
        let mut command = Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .arg("--render-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (send, requests) = mpsc::channel::<Request>();
        let (results, recv) = mpsc::channel();
        std::thread::Builder::new().spawn(move || -> Result<()> {
            for req in requests {
                writeln!(input, "{}", serde_json::to_string(&req)?)?;
                input.flush()?;
                let mut line = String::new();
                output.by_ref().take(8 << 20).read_line(&mut line)?;
                let header: Response = serde_json::from_str(&line)?;
                let result = match header {
                    Err(msg) => Err(anyhow::anyhow!(msg)),
                    Ok(info) => {
                        let [w, h] = info.size;
                        ensure!(
                            info.size == req.1.size || info.size == [384, 384],
                            "Invalid frame size"
                        );
                        let mut pixels = vec![0; w as usize * h as usize * 4];
                        output.read_exact(&mut pixels)?;
                        Ok((
                            info,
                            PixelsPreview {
                                width: w as _,
                                height: h as _,
                                pixels,
                                bytes: 0,
                            },
                        ))
                    }
                };
                if results.send(result).is_err() {
                    break;
                }
            }
            Ok(())
        })?;
        Ok(Self { child, send, recv })
    }
}
#[derive(Default)]
pub struct Session {
    worker: Option<Worker>,
    fallback: bool,
    executable: Option<PathBuf>,
}
impl Session {
    pub fn with_executable(path: PathBuf) -> Self {
        Self {
            executable: Some(path),
            ..Default::default()
        }
    }
    pub fn render(&mut self, path: PathBuf, mut o: Options) -> Result<Frame> {
        for _ in 0..2 {
            if self.worker.is_none() {
                self.worker = Some(
                    Worker::start(
                        &self
                            .executable
                            .clone()
                            .map_or_else(std::env::current_exe, Ok)?,
                    )
                    .context("Starting isolated renderer")?,
                );
            }
            let worker = self.worker.as_mut().unwrap();
            o.cpu |= self.fallback;
            if worker.send.send((path.clone(), o.clone())).is_ok()
                && let Ok(mut result) = worker.recv.recv_timeout(std::time::Duration::from_secs(20))
            {
                if self.fallback
                    && let Ok((i, _)) = &mut result
                {
                    i.device = "CPU fallback • renderer restarted".into();
                }
                return result;
            }
            self.worker = None;
            if o.cpu {
                break;
            }
            self.fallback = true;
        }
        anyhow::bail!("Preview process stopped or timed out")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires built studio binary and a local drawable"]
    fn recover_after_process_exit() -> Result<()> {
        let path = PathBuf::from(std::env::var_os("VWS_TEST_MODEL").context("Set VWS_TEST_MODEL")?);
        let mut session = Session::with_executable(PathBuf::from(
            std::env::var_os("VWS_TEST_EXE").context("Set VWS_TEST_EXE")?,
        ));
        let opts = Options::default();
        let (report, _) = session.render(path.clone(), opts.clone())?;
        assert!(!report.device.starts_with("CPU"), "{}", report.device);
        session.worker.as_mut().unwrap().child.kill()?;
        session.worker.as_mut().unwrap().child.wait()?;
        let (report, img) = session.render(path.clone(), opts.clone())?;
        assert!(report.device.contains("restarted"));
        assert_eq!(img.pixels.len(), 384 * 384 * 4);
        assert!(
            session
                .render(path.with_extension("bad"), opts.clone())
                .is_err()
        );
        assert!(session.render(path, opts).is_ok());
        Ok(())
    }
}

#[test]
fn animation_uses_half_frame_samples() {
    let frames = vec![
        vec![(1, 0, [0.; 4]), (2, 1, [0., 0., 0., 1.])],
        vec![(1, 0, [2.; 4]), (2, 1, [0., 0., 1., 0.])],
    ];
    let pose = sample_pose(&frames, std::time::Duration::from_secs_f64(1. / 60.));
    assert!((pose[0].2[0] - 1.).abs() < 1e-5);
    assert!((pose[1].2[2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    assert_eq!(
        sample_pose(&frames, std::time::Duration::from_secs(1)),
        frames[0]
    );
}
