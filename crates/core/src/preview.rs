use crate::{WeaponPackProject, asset_name, textures::Resource};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone)]
pub struct PixelsPreview {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub bytes: usize,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize, Debug)]
pub struct Material {
    pub shader: u32,
    pub bump: f32,
    pub specular: f32,
    pub falloff: f32,
    pub fresnel: f32,
    pub emissive: f32,
    pub bucket: u8,
    pub maps: [String; 3],
}
#[derive(Clone, serde::Serialize, serde::Deserialize, Debug)]
pub struct Part {
    pub first: usize,
    pub count: usize,
    pub material: usize,
}
#[derive(Clone, Debug)]
pub struct Bone {
    pub tag: u16,
    pub parent: i16,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}
pub struct BlockMap {
    pub bc1: bool,
    pub levels: u32,
    pub data: Vec<u8>,
}
impl BlockMap {
    fn decode_top(&self, width: usize, height: usize) -> Result<PixelsPreview> {
        ensure!(
            self.levels > 0 && (1..=4096).contains(&width) && (1..=4096).contains(&height),
            "Invalid native texture layout"
        );
        let codec = if self.bc1 {
            texpresso::Format::Bc1
        } else {
            texpresso::Format::Bc3
        };
        let bytes = codec.compressed_size(width, height);
        let data = self
            .data
            .get(..bytes)
            .context("Incomplete native texture")?;
        let mut pixels = vec![0; width * height * 4];
        codec.decompress(data, width, height, &mut pixels);
        Ok(PixelsPreview {
            width,
            height,
            pixels,
            bytes,
        })
    }
}
#[derive(Default)]
pub struct Mesh {
    pub blocks: BTreeMap<String, BlockMap>,
    pub native_blocks: bool,
    pub vertices: Vec<[f32; 5]>,
    pub bones: Vec<Bone>,
    pub influences: Vec<[(u16, u8); 4]>,
    pub normals: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub textures: BTreeMap<String, PixelsPreview>,
    pub texture_sources: BTreeMap<PathBuf, Option<(u64, SystemTime)>>,
    pub materials: Vec<Material>,
    pub parts: Vec<Part>,
    pub lod: usize,
    pub available: Vec<usize>,
}

struct Buffers<'a>(&'a [u8], usize);
impl Buffers<'_> {
    fn read<const N: usize>(&self, at: usize) -> Result<[u8; N]> {
        Ok(self
            .0
            .get(at..at + N)
            .context("Truncated model")?
            .try_into()?)
    }
    fn short(&self, at: usize) -> Result<usize> {
        Ok(u16::from_le_bytes(self.read(at)?) as usize)
    }
    fn word(&self, at: usize) -> Result<usize> {
        Ok(u32::from_le_bytes(self.read(at)?) as usize)
    }
    fn float(&self, at: usize) -> Result<f32> {
        let f = f32::from_le_bytes(self.read(at)?);
        ensure!(f.is_finite() && f.abs() < 1e12, "Invalid vertex");
        Ok(f)
    }
    fn ptr(&self, at: usize) -> Result<usize> {
        let addr = u64::from_le_bytes(self.read(at)?);
        let offset = (addr & 0x0fffffff) as usize;
        match addr >> 28 {
            5 if offset < self.1 => Ok(offset),
            6 if self.1 + offset < self.0.len() => Ok(self.1 + offset),
            _ => anyhow::bail!("Invalid drawable pointer"),
        }
    }
    fn list(&self, at: usize) -> Result<Vec<usize>> {
        let count = self.short(at + 8)?;
        ensure!(count <= 512, "Model list too large");
        let items = self.ptr(at)?;
        (0..count).map(|i| self.ptr(items + i * 8)).collect()
    }
}

impl Buffers<'_> {
    fn string(&self, at: usize) -> Result<String> {
        let bytes = self.0.get(at..).context("Missing texture name")?;
        let end = bytes
            .iter()
            .take(1024)
            .position(|&b| b == 0)
            .context("Invalid texture name")?;
        Ok(String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase())
    }
    fn skeleton(&self) -> Result<Vec<Bone>> {
        let Ok(sk) = self.ptr(24) else {
            return Ok(vec![]);
        };
        let count = self.short(sk + 94)?;
        if count == 0 {
            return Ok(vec![]);
        }
        ensure!(count <= 1024, "Too many bones");
        let start = self.ptr(sk + 32)?;
        (0..count)
            .map(|index| {
                let at = start + 80 * index;
                let vec3 = |p| -> Result<_> {
                    Ok([self.float(p)?, self.float(p + 4)?, self.float(p + 8)?])
                };
                let parent = self.short(at + 50)? as i16;
                ensure!(
                    parent >= -1 && parent < index as i16,
                    "Invalid bone hierarchy"
                );
                Ok(Bone {
                    tag: self.short(at + 68)? as u16,
                    parent,
                    translation: vec3(at + 16)?,
                    rotation: [
                        self.float(at)?,
                        self.float(at + 4)?,
                        self.float(at + 8)?,
                        self.float(at + 12)?,
                    ],
                    scale: vec3(at + 32)?,
                })
            })
            .collect()
    }
    fn materials(&self) -> Result<Vec<Material>> {
        let Ok(group) = self.ptr(16) else {
            return Ok(vec![]);
        };
        if self.short(group + 24)? == 0 {
            return Ok(vec![]);
        }
        self.list(group + 16)?
            .into_iter()
            .map(|s| {
                let mut m = Material {
                    bump: 1.,
                    specular: 1.,
                    falloff: 64.,
                    fresnel: 0.35,
                    shader: self.word(s + 8)? as u32,
                    bucket: self.read::<1>(s + 17)?[0],
                    ..Default::default()
                };
                let count = self.read::<1>(s + 16)?[0] as usize;
                if count == 0 {
                    return Ok(m);
                }
                // Legacy shader parameters are followed by inline vector data, then sampler hashes.
                let base = self.ptr(s)?;
                let mut hashes = base + 16 * count;
                for i in 0..count {
                    hashes += self.read::<1>(base + 16 * i)?[0] as usize * 16;
                }
                for i in 0..count {
                    if self.read::<1>(base + 16 * i)?[0] != 0 {
                        if let Ok(at) = self.ptr(base + 16 * i + 8)
                            && let Ok(value) = self.float(at)
                        {
                            match self.word(hashes + 4 * i)? {
                                4134611841 => m.bump = value.clamp(0., 8.),
                                4095226703 => m.specular = value.clamp(0., 16.),
                                2272544384 => m.falloff = value.clamp(1., 512.),
                                666481402 => m.fresnel = value.clamp(0., 1.),
                                1592520008 => m.emissive = value.clamp(0., 32.),
                                _ => {}
                            }
                        }
                        continue;
                    }
                    let slot = match self.word(hashes + 4 * i)? {
                        4059966321 | 726757629 => 0,
                        1186448975 => 1,
                        1619499462 => 2,
                        _ => continue,
                    };
                    if let Ok(tex) = self.ptr(base + 16 * i + 8)
                        && let Ok(name) = self.ptr(tex + 40)
                    {
                        m.maps[slot] = self.string(name)?;
                    }
                }
                Ok(m)
            })
            .collect()
    }
}
impl WeaponPackProject {
    pub fn preview_dictionary(&self, name: &str) -> Option<String> {
        fn lookup(n: &crate::Node, model: &str) -> Option<String> {
            if n.field("modelName").trim().eq_ignore_ascii_case(model) {
                let txd = n.field("txdName").trim();
                if !txd.is_empty()
                    && !txd.eq_ignore_ascii_case("null")
                    && txd
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-+".contains(&b))
                {
                    return Some(txd.to_ascii_lowercase());
                }
            }
            n.children.iter().find_map(|child| lookup(child, model))
        }
        let stem = Path::new(name).file_stem()?.to_str()?.to_ascii_lowercase();
        self.metadata
            .iter()
            .filter(|file| file.kind == crate::MetaKind::Archetypes)
            .find_map(|file| lookup(&file.root, stem.strip_suffix("_hi").unwrap_or(&stem)))
    }
    pub fn mesh(&self, folder: &Path, name: &str) -> Result<Mesh> {
        Mesh::load_with_maps(
            &self.drawable_path(folder, name)?,
            0,
            64 * 1024 * 1024,
            self.preview_dictionary(name).as_deref(),
            None,
        )
    }
    pub fn drawable_path(&self, folder: &Path, name: &str) -> Result<std::path::PathBuf> {
        asset_name(name)?;
        ensure!(self.assets.contains(name), "Unknown asset");
        Ok(folder.join("assets").join(name))
    }
}
const MAX_LIBRARY_INDEX_BYTES: u64 = 8 * 1024 * 1024;

fn library_dictionary(name: &str) -> bool {
    asset_name(name).is_ok()
        && Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
}

fn library_index(path: &Path) -> Result<std::sync::Arc<BTreeMap<String, String>>> {
    use std::sync::{Arc, Mutex};
    type Index = Arc<BTreeMap<String, String>>;
    static INDEX: Mutex<Option<(std::path::PathBuf, std::time::SystemTime, u64, Index)>> =
        Mutex::new(None);
    let file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_LIBRARY_INDEX_BYTES,
        "Invalid texture index"
    );
    let time = meta.modified()?;
    let mut cache = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((file, modified, len, index)) = cache.as_ref()
        && file == path
        && *modified == time
        && *len == meta.len()
    {
        return Ok(index.clone());
    }
    let index: Index = Arc::new(serde_json::from_reader(std::io::BufReader::new(file))?);
    ensure!(!index.is_empty(), "Empty texture index");
    *cache = Some((path.to_owned(), time, meta.len(), index.clone()));
    Ok(index)
}
impl Mesh {
    fn texture_stamp(path: &Path) -> Option<(u64, SystemTime)> {
        let metadata = path.metadata().ok()?;
        Some((metadata.len(), metadata.modified().ok()?))
    }

    fn track_texture(&mut self, path: &Path) {
        self.texture_sources
            .insert(path.to_owned(), Self::texture_stamp(path));
    }

    pub fn textures_current(&self) -> bool {
        self.texture_sources
            .iter()
            .all(|(path, stamp)| Self::texture_stamp(path) == *stamp)
    }

    pub fn load(path: &Path, requested: usize, texture_budget: usize) -> Result<Self> {
        Self::load_with_maps(path, requested, texture_budget, None, None)
    }
    /// Index the staged CodeWalker import before publishing it as a read-only cache.
    pub fn index_library(dir: &Path) -> Result<()> {
        let mut files = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
        files.sort_by_key(|entry| entry.file_name());
        let ytd_files: Vec<_> = files
            .into_iter()
            .filter(|file| {
                file.file_type().is_ok_and(|t| t.is_file())
                    && file.file_name().to_str().is_some_and(library_dictionary)
            })
            .collect();
        use rayon::prelude::*;
        let scanned: Vec<_> = ytd_files
            .par_iter()
            .filter_map(|file| {
                let names = Resource::dictionary_names(&file.path()).ok()?;
                let name = file.file_name().to_string_lossy().into_owned();
                Some((name, names))
            })
            .collect();
        let mut index = BTreeMap::new();
        for (name, names) in scanned {
            // The names scan only reads metadata. Prove at least one dictionary can
            // supply pixels before the caller replaces a working library.
            if index.is_empty()
                && !Resource::read_maps(&dir.join(&name), |_| true).is_ok_and(|dict| {
                    dict.texture_names()
                        .enumerate()
                        .any(|(i, key)| !key.trim().is_empty() && dict.decode_map(i, 4).is_ok())
                })
            {
                continue;
            }
            for key in names.into_iter().filter(|key| !key.trim().is_empty()) {
                index.entry(key).or_insert_with(|| name.clone());
            }
        }
        ensure!(
            !index.is_empty(),
            "No usable textures found in the imported dictionaries"
        );
        let bytes = serde_json::to_vec(&index)?;
        ensure!(
            bytes.len() as u64 <= MAX_LIBRARY_INDEX_BYTES,
            "Texture index is too large"
        );
        use std::io::Write;
        std::fs::File::create_new(dir.join("textures.json"))?.write_all(&bytes)?;
        Ok(())
    }
    pub fn load_with_maps(
        path: &Path,
        requested: usize,
        texture_budget: usize,
        dictionary: Option<&str>,
        library: Option<&Path>,
    ) -> Result<Self> {
        Self::load_for_viewport(path, requested, texture_budget, dictionary, library, 4096)
    }
    pub fn switch_lod(&mut self, path: &Path, lod: usize) -> Result<()> {
        let resource = Resource::load(path)?;
        let (data, system) = resource.buffers();
        let mut mesh = Self::parse(Buffers(data, system), lod)?;
        ensure!(
            mesh.materials.len() == self.materials.len(),
            "Material layout changed"
        );
        // The shader group belongs to the drawable, shared by all of its LODs.
        mesh.materials = std::mem::take(&mut self.materials);
        mesh.textures = std::mem::take(&mut self.textures);
        mesh.texture_sources = std::mem::take(&mut self.texture_sources);
        mesh.blocks = std::mem::take(&mut self.blocks);
        mesh.native_blocks = self.native_blocks;
        *self = mesh;
        Ok(())
    }
    pub fn load_for_viewport(
        path: &Path,
        requested: usize,
        texture_budget: usize,
        dictionary: Option<&str>,
        library: Option<&Path>,
        max_side: usize,
    ) -> Result<Self> {
        Self::load_maps(
            path,
            requested,
            texture_budget,
            dictionary,
            library,
            max_side,
            false,
        )
    }
    pub fn load_maps(
        path: &Path,
        requested: usize,
        texture_budget: usize,
        dictionary: Option<&str>,
        library: Option<&Path>,
        max_side: usize,
        native_blocks: bool,
    ) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ydr")),
            "Choose a drawable"
        );
        let resource = Resource::load(path)?;
        let (data, system) = resource.buffers();
        let mut mesh = Mesh::parse(Buffers(data, system), requested)?;
        mesh.native_blocks = native_blocks;
        let mut remaining = texture_budget;
        mesh.collect_maps(&resource, &mut remaining, max_side);
        drop(resource);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Invalid model path")?;
        let normal = stem.strip_suffix("_hi").unwrap_or(stem);
        let base = normal.split("_mag").next().unwrap_or(normal);
        let mut files = vec![
            path.with_file_name(format!("{normal}+hi.ytd")),
            path.with_extension("ytd"),
            path.with_file_name(format!("{normal}.ytd")),
            path.with_file_name(format!("{base}+hi.ytd")),
            path.with_file_name(format!("{base}.ytd")),
        ];
        if let Some(txd) = dictionary.filter(|s| {
            !s.is_empty()
                && s.len() <= 255
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-+".contains(&b))
        }) {
            files.insert(0, path.with_file_name(format!("{txd}.ytd")));
            files.insert(0, path.with_file_name(format!("{txd}+hi.ytd")));
        }
        if let Some(root) = library {
            let mut external = files
                .iter()
                .filter_map(|f| f.file_name().map(|name| root.join(name)))
                .collect::<Vec<_>>();
            files.append(&mut external);
        }
        let mut visited = std::collections::HashSet::new();
        let load_dictionary = |mesh: &Self, path: &Path| {
            let infer = mesh.materials.len() == 1
                && mesh.materials[0].shader == 0
                && mesh.materials[0].maps[0].is_empty();
            let mut first = true;
            Resource::read_maps(path, |key| {
                let fallback = infer && std::mem::take(&mut first);
                fallback
                    || (!mesh.textures.contains_key(key)
                        && mesh
                            .materials
                            .iter()
                            .any(|m| m.maps.iter().any(|n| n == key)))
            })
        };
        for file in files.drain(..) {
            if mesh.materials.iter().all(|m| {
                m.shader != 0
                    && m.maps
                        .iter()
                        .all(|name| name.is_empty() || mesh.textures.contains_key(name))
            }) {
                break;
            }
            if remaining < 64 || !visited.insert(file.clone()) {
                continue;
            }
            // A missing higher-priority dictionary may appear while the viewer stays open.
            mesh.track_texture(&file);
            if file.is_file()
                && let Ok(dict) = load_dictionary(&mesh, &file)
            {
                mesh.collect_maps(&dict, &mut remaining, max_side);
            }
        }
        // A shared map is safe to infer only when exactly one sibling supplies it.
        let mut wanted = mesh
            .materials
            .iter()
            .flat_map(|m| &m.maps)
            .filter(|n| !n.is_empty() && !mesh.textures.contains_key(*n))
            .cloned()
            .map(|n| (n, Vec::new()))
            .collect::<BTreeMap<_, _>>();
        if remaining >= 64
            && !wanted.is_empty()
            && let Some(parent) = path.parent()
            && let Ok(entries) = parent.read_dir()
        {
            mesh.track_texture(parent);
            let siblings = entries
                .flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("ytd"))
                        && e.file_type().is_ok_and(|k| k.is_file())
                })
                .take(257)
                .collect::<Vec<_>>();
            if siblings.len() <= 256 {
                use rayon::prelude::*;
                let scanned: Vec<_> = siblings
                    .par_iter()
                    .filter_map(|entry| {
                        let p = entry.path();
                        let names = Resource::dictionary_names(&p).ok()?;
                        Some((p, names))
                    })
                    .collect();
                for (p, names) in scanned {
                    for name in names {
                        if let Some(matches) = wanted.get_mut(&name) {
                            matches.push(p.clone());
                        }
                    }
                }
                for matches in wanted.values().filter(|v| v.len() == 1) {
                    let file = &matches[0];
                    if visited.len() >= 20 || !visited.insert(file.clone()) {
                        continue;
                    }
                    mesh.track_texture(file);
                    if let Ok(dict) = load_dictionary(&mesh, file) {
                        for (i, name) in dict.texture_names().enumerate() {
                            let key = name.to_ascii_lowercase();
                            if wanted.get(&key).is_some_and(|sources| sources.len() == 1) {
                                mesh.collect_map(&dict, i, key, &mut remaining, max_side);
                            }
                        }
                    }
                }
            }
        }
        if remaining >= 64
            && let Some(dir) = library
            && dir.is_dir()
            && wanted.keys().any(|k| !mesh.textures.contains_key(k))
        {
            // Only use simple dictionary filenames. A missing or stale index falls back to scanning.
            let index_path = dir.join("textures.json");
            mesh.track_texture(&index_path);
            if let Ok(index) = library_index(&index_path) {
                for key in wanted.keys() {
                    if mesh.textures.contains_key(key) {
                        continue;
                    }
                    if let Some(name) = index.get(key)
                        && library_dictionary(name)
                    {
                        let path = dir.join(name);
                        mesh.track_texture(&path);
                        if visited.insert(path.clone())
                            && !path.is_symlink()
                            && let Ok(dict) = load_dictionary(&mesh, &path)
                        {
                            mesh.collect_maps(&dict, &mut remaining, max_side);
                        }
                    }
                }
                if remaining < 64
                    || wanted
                        .keys()
                        .all(|n| mesh.textures.contains_key(n) || !index.contains_key(n))
                {
                    return Ok(mesh);
                }
            }
            mesh.track_texture(dir);
            let mut candidates = std::fs::read_dir(dir)?
                .flatten()
                .take(2048)
                .filter(|file| {
                    file.file_type().is_ok_and(|t| t.is_file())
                        && file
                            .path()
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
                        && !visited.contains(&file.path())
                })
                .collect::<Vec<_>>();
            candidates.sort_by_key(|e| e.file_name());
            use rayon::prelude::*;
            let matching: Vec<_> = candidates
                .par_iter()
                .filter_map(|file| {
                    let p = file.path();
                    let names = Resource::dictionary_names(&p).ok()?;
                    if names
                        .iter()
                        .any(|n| wanted.contains_key(n) && !mesh.textures.contains_key(n))
                    {
                        Some(p)
                    } else {
                        None
                    }
                })
                .collect();
            for p in matching {
                mesh.track_texture(&p);
                if let Ok(dict) = load_dictionary(&mesh, &p) {
                    mesh.collect_maps(&dict, &mut remaining, max_side);
                }
                if remaining < 64 || wanted.keys().all(|n| mesh.textures.contains_key(n)) {
                    break;
                }
            }
        }
        Ok(mesh)
    }
    fn collect_maps(&mut self, dict: &Resource, remaining: &mut usize, max_side: usize) {
        for (i, name) in dict.texture_names().enumerate() {
            let key = name.to_ascii_lowercase();
            if self.textures.contains_key(&key) {
                continue;
            }
            if self.materials.len() == 1
                && self.materials[0].shader == 0
                && self.materials[0].maps[0].is_empty()
            {
                self.materials[0].maps[0] = key.clone();
            }
            if !self.materials.iter().any(|m| m.maps.contains(&key)) {
                continue;
            }
            self.collect_map(dict, i, key, remaining, max_side);
        }
    }
    fn collect_map(
        &mut self,
        dict: &Resource,
        i: usize,
        key: String,
        remaining: &mut usize,
        max_side: usize,
    ) {
        let limit = ((*remaining / 4) as f64).sqrt() as usize;
        if limit < 4 {
            return;
        }
        if self.native_blocks
            && let Some((img, blocks)) = dict.compressed_map(i, limit.min(max_side.clamp(4, 4096)))
        {
            *remaining -= img.width * img.height * 4;
            self.blocks.insert(key.clone(), blocks);
            self.textures.insert(key, img);
            return;
        }
        if let Ok(img) = dict.decode_map(i, limit.min(max_side.clamp(4, 4096)))
            && img.pixels.len() <= *remaining
        {
            *remaining -= img.pixels.len();
            self.textures.insert(key, img);
        }
    }
    fn parse(b: Buffers<'_>, requested: usize) -> Result<Self> {
        let mut mesh = Self {
            materials: b.materials()?,
            bones: b.skeleton()?,
            ..Default::default()
        };
        if mesh.materials.is_empty() {
            mesh.materials.push(Material::default());
        }
        mesh.available = (0..4).filter(|&i| b.ptr(0x50 + i * 8).is_ok()).collect();
        mesh.lod = *mesh
            .available
            .iter()
            .min_by_key(|i| i.abs_diff(requested))
            .context("No supported drawable LOD")?;
        let lod = b.ptr(0x50 + mesh.lod * 8)?;
        for model in b.list(lod)? {
            let mapping = b.ptr(model + 0x20).ok();
            for (slot, geometry) in b.list(model + 8)?.into_iter().enumerate() {
                let material = if let Some(ptr) = mapping {
                    b.short(ptr + slot * 2)?
                } else {
                    0
                };
                ensure!(material < mesh.materials.len(), "Invalid shader mapping");
                ensure!(mesh.parts.len() < 2048, "Too many drawable parts");
                let first = mesh.triangles.len();
                let vb = b.ptr(geometry + 0x18)?;
                let ib = b.ptr(geometry + 0x38)?;
                let stride = b.short(vb + 8)?;
                let count = b.word(vb + 0x18)?;
                let indices = b.word(ib + 8)?;
                let start = mesh.vertices.len();
                ensure!(
                    stride >= 12
                        && start + count <= 400_000
                        && indices % 3 == 0
                        && mesh.triangles.len() + indices / 3 <= 400_000,
                    "Invalid or oversized geometry"
                );
                // Some Legacy exporters populate only VertexBuffer.Data2.
                let vertices = if b.read::<8>(vb + 0x10)? == [0; 8] {
                    b.ptr(vb + 0x20)?
                } else {
                    b.ptr(vb + 0x10)?
                };
                let faces = b.ptr(ib + 0x10)?;
                let decl = b.ptr(vb + 0x30)?;
                let flags = b.word(decl)?;
                let types = u64::from_le_bytes(b.read(decl + 8)?);
                ensure!(
                    flags & 1 != 0 && types & 15 == 6,
                    "Unsupported position format"
                );
                let mut normal = None;
                let mut uv = 0;
                for k in 0..6 {
                    if flags & (1 << k) != 0 {
                        if k == 3 && (types >> 12) & 15 == 6 {
                            normal = Some(uv);
                        }
                        uv += match (types >> (4 * k)) & 15 {
                            1 | 2 | 8..=10 => 4,
                            3 | 5 => 8,
                            6 => 12,
                            7 => 16,
                            _ => anyhow::bail!("Unsupported vertex layout"),
                        };
                    }
                }
                let uv_type = if flags & 64 != 0 {
                    (types >> 24) & 15
                } else {
                    0
                };
                ensure!(
                    uv + match uv_type {
                        5 => 8,
                        1 => 4,
                        _ => 0,
                    } <= stride,
                    "Invalid vertex stride"
                );
                let binding = b.word(model + 40)?;
                let skin = !mesh.bones.is_empty() && (binding >> 8) & 255 == 1 && flags & 6 == 6;
                let palette = if skin {
                    b.ptr(geometry + 104).ok()
                } else {
                    None
                };
                let palette_size = if skin { b.short(geometry + 114)? } else { 0 };
                mesh.influences.reserve(count);
                mesh.normals.reserve(count);
                mesh.vertices.reserve(count);
                mesh.triangles.reserve(indices / 3);
                for v in 0..count {
                    let p = vertices + v * stride;
                    let mut influence = [(0, 0); 4];
                    if skin {
                        let weights = b.read::<4>(p + 12)?;
                        let indices = b.read::<4>(p + 16)?;
                        for j in 0..4 {
                            let mut id = indices[j] as usize;
                            if let Some(table) = palette
                                && id < palette_size
                            {
                                id = b.short(table + 2 * id)?;
                            }
                            if id < mesh.bones.len() {
                                influence[j] = (id as u16, weights[j]);
                            }
                        }
                    } else if !mesh.bones.is_empty() {
                        influence[0] = ((binding >> 24) as u16, 255);
                    }
                    mesh.influences.push(influence);
                    let (u, t) = if uv_type == 5 {
                        (b.float(p + uv)?, b.float(p + uv + 4)?)
                    } else {
                        if uv_type == 1 {
                            let half = |at| -> Result<f32> {
                                let f = half::f16::from_bits(b.short(at)? as u16).to_f32();
                                ensure!(f.is_finite(), "Invalid UV");
                                Ok(f)
                            };
                            (half(p + uv)?, half(p + uv + 2)?)
                        } else {
                            (0., 0.)
                        }
                    };
                    mesh.normals.push(if let Some(n) = normal {
                        [b.float(p + n)?, b.float(p + n + 4)?, b.float(p + n + 8)?]
                    } else {
                        [0.; 3]
                    });
                    mesh.vertices
                        .push([b.float(p)?, b.float(p + 4)?, b.float(p + 8)?, u, t]);
                }
                for i in (0..indices).step_by(3) {
                    let mut tri = [0; 3];
                    for (k, id) in tri.iter_mut().enumerate() {
                        let local = b.short(faces + 2 * (i + k))?;
                        ensure!(local < count, "Invalid triangle index");
                        *id = (start + local) as u32;
                    }
                    mesh.triangles.push(tri);
                }
                if mesh.triangles.len() > first {
                    mesh.parts.push(Part {
                        first,
                        count: mesh.triangles.len() - first,
                        material,
                    });
                }
            }
        }
        ensure!(!mesh.triangles.is_empty(), "No triangles to display");
        Ok(mesh)
    }

    pub fn render(&self, yaw: f32, pitch: f32, zoom: f32) -> Result<PixelsPreview> {
        self.render_visible(yaw, pitch, zoom, &[], [0.; 2])
    }
    pub fn render_visible(
        &self,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        hidden: &[usize],
        pan: [f32; 2],
    ) -> Result<PixelsPreview> {
        const N: usize = 384;
        let mut image = PixelsPreview {
            width: N,
            height: N,
            pixels: [26, 29, 35, 255].repeat(N * N),
            bytes: 0,
        };
        let mut depth = vec![f32::NEG_INFINITY; N * N];
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in &self.vertices {
            for i in 0..3 {
                lo[i] = lo[i].min(v[i]);
                hi[i] = hi[i].max(v[i]);
            }
        }
        let extent = (0..3).map(|i| hi[i] - lo[i]).fold(0f32, f32::max);
        ensure!(extent > 1e-8, "Empty bounds");
        let scale = 310. * zoom.clamp(0.3, 4.) / extent;
        let (s, c) = yaw.sin_cos();
        let (t, d) = pitch.sin_cos();
        let points: Vec<_> = self
            .vertices
            .iter()
            .map(|v| {
                let [x, y, z] = std::array::from_fn(|i| (v[i] - (lo[i] + hi[i]) * 0.5) * scale);
                let forward = x * s + y * c;
                [
                    192. + pan[0] * 192. - x * c + y * s,
                    192. - pan[1] * 192. - z * d + forward * t,
                    forward * d + z * t,
                    v[3],
                    v[4],
                ]
            })
            .collect();
        let mut budget = 60_000_000usize;
        // Native maps have no RGBA buffer. Decode each visible diffuse map once per frame.
        let mut decoded = BTreeMap::new();
        for (id, part) in self.parts.iter().enumerate() {
            if hidden.contains(&id) {
                continue;
            }
            let key = &self.materials[part.material].maps[0];
            let texture = self.textures.get(key);
            if let Some(tex) = texture
                && tex.pixels.is_empty()
                && let std::collections::btree_map::Entry::Vacant(slot) = decoded.entry(key)
            {
                let blocks = self.blocks.get(key).context("Missing native texture")?;
                slot.insert(blocks.decode_top(tex.width, tex.height)?);
            }
            let texture = decoded.get(key).or(texture);
            if let Some(tex) = texture {
                ensure!(
                    tex.width > 0
                        && tex.height > 0
                        && tex
                            .width
                            .checked_mul(tex.height)
                            .is_some_and(|n| n <= tex.pixels.len() / 4),
                    "Invalid texture pixel buffer"
                );
            }
            for tri in &self.triangles[part.first..part.first + part.count] {
                let [a, b, c] = tri.map(|i| points[i as usize]);
                let bounds = |i: usize| {
                    let low = a[i].min(b[i]).min(c[i]);
                    let high = a[i].max(b[i]).max(c[i]);
                    (low.floor() as usize).min(N)..(high.ceil() as usize).min(N)
                };
                let xr = bounds(0);
                let yr = bounds(1);
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let det = ab[0] * ac[1] - ab[1] * ac[0];
                if det.abs() < 0.0001 {
                    continue;
                }
                let inv_det = 1.0 / det;
                budget = budget
                    .checked_sub(xr.len() * yr.len())
                    .context("Preview too complex at this zoom")?;
                let nx = ab[1] * ac[2] - ab[2] * ac[1];
                let ny = ab[2] * ac[0] - ab[0] * ac[2];
                let light = 0.32
                    + 0.68 * (det - ny * 0.6 + nx * 0.25).abs()
                        / (1.2 * (nx * nx + ny * ny + det * det).sqrt());
                for y in yr {
                    for x in xr.clone() {
                        let dx = x as f32 + 0.5 - a[0];
                        let dy = y as f32 + 0.5 - a[1];
                        let u = (dx * ac[1] - dy * ac[0]) * inv_det;
                        let v = (dy * ab[0] - dx * ab[1]) * inv_det;
                        if u < 0. || v < 0. || u + v > 1. {
                            continue;
                        }
                        let interpolate = |k: usize| a[k] * (1. - u - v) + b[k] * u + c[k] * v;
                        let pos = y * N + x;
                        let z = interpolate(2);
                        if z <= depth[pos] {
                            continue;
                        }
                        depth[pos] = z;
                        let color = if let Some(tex) = texture {
                            let coord = |k, n: usize| {
                                let t = interpolate(k);
                                (((t - t.floor()) * n as f32) as usize).min(n - 1)
                            };
                            let p = (coord(4, tex.height) * tex.width + coord(3, tex.width)) * 4;
                            &tex.pixels[p..p + 3]
                        } else {
                            &[184, 196, 214][..]
                        };
                        for k in 0..3 {
                            image.pixels[pos * 4 + k] = (color[k] as f32 * light) as u8;
                        }
                    }
                }
            }
        }
        Ok(image)
    }
}
