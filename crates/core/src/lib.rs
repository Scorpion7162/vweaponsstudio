mod preview;
pub use preview::{BlockMap, Bone, Material, Mesh, Part, PixelsPreview};
mod export;
pub use export::{ExportProgress, ExportSummary, rollback_export};
mod builder;
mod resource;
mod textures;
mod xml;
mod ydr;
pub use textures::{ResizeSession, TextureCompression, TextureInfo, TextureLimits, TextureResize};

use anyhow::{Context, Result, ensure};
pub use builder::{Archetype, BaseWeapon};
pub use resource::{
    BuildOptions, ComponentKind, ExportGuide, InventoryItem, MetaFile, MetaKind, hash_name,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
pub use xml::{Children, Node};

// Text documents are parsed in memory. Binary streaming assets are handled separately.
const DOCUMENT_LIMIT: u64 = 256 * 1024 * 1024;

pub fn read_document(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind};
    let file = fs::File::open(path)?;
    let info = file.metadata()?;
    let invalid = || {
        Error::new(
            ErrorKind::InvalidData,
            format!(
                "Expected a regular document of at most 256 MiB: {}",
                path.display()
            ),
        )
    };
    if !info.is_file() || info.len() > DOCUMENT_LIMIT {
        return Err(invalid());
    }
    let mut bytes = Vec::with_capacity(info.len().min(16 * 1024 * 1024) as usize + 1);
    file.take(DOCUMENT_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > DOCUMENT_LIMIT {
        return Err(invalid());
    }
    Ok(bytes)
}

pub fn read_text(path: impl AsRef<Path>) -> Result<String> {
    Ok(String::from_utf8(read_document(path.as_ref())?)?)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponEntry {
    #[serde(default)]
    pub patch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<Archetype>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_weapon: Option<BaseWeapon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_class: Option<Archetype>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_folder: Option<usize>,
    pub info: Node,
    pub assets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponFolder {
    pub name: String,
    pub patch: bool,
    pub class: Option<Archetype>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentEntry {
    pub info: Node,
    pub assets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponTemplate {
    pub id: String,
    pub metadata: Vec<MetaFile>,
}

impl WeaponTemplate {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(serde_json::from_slice(&read_document(path)?)?)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponPackProject {
    version: u32,
    source_layout: Option<Vec<resource::SourceLayout>>,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    pub weapons: Vec<WeaponEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weapon_folders: Vec<WeaponFolder>,
    pub components: Vec<ComponentEntry>,
    pub assets: BTreeSet<String>,
    pub metadata: Vec<MetaFile>,
}

impl WeaponPackProject {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            version: 1,
            source_layout: None,
            name: name.into(),
            author: String::new(),
            weapons: vec![],
            weapon_folders: vec![],
            components: vec![],
            assets: BTreeSet::new(),
            metadata: vec![],
        }
    }

    pub fn summary(folder: &Path) -> Result<(String, usize)> {
        #[derive(Deserialize)]
        struct Summary {
            version: u32,
            name: String,
            weapons: Vec<serde::de::IgnoredAny>,
        }

        let summary: Summary =
            serde_json::from_slice(&read_document(&folder.join("project.json"))?)?;
        ensure!(
            summary.version == 1,
            "Unsupported project version {}",
            summary.version
        );
        Ok((summary.name, summary.weapons.len()))
    }
    pub fn load(folder: &Path) -> Result<Self> {
        Self::load_manifest(&folder.join("project.json"))
    }
    pub fn load_manifest(path: &Path) -> Result<Self> {
        let mut project: Self = serde_json::from_slice(&read_document(path)?)?;
        ensure!(
            project.version == 1,
            "Unsupported project version {}",
            project.version
        );
        for asset in &project.assets {
            asset_name(asset)?;
        }
        project.validate_source_layout()?;
        project.complete_reference_metadata();
        Ok(project)
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        self.autosave(folder, 0).map(|_| ())
    }

    pub fn autosave(&self, folder: &Path, retain: usize) -> Result<bool> {
        self.write_manifest(folder, retain, || Ok(()), None)
    }

    /// Verify the current manifest before accepting an unchanged save or committing a replacement.
    /// Returns whether the manifest changed and the SHA-256 digest of its serialized bytes.
    pub fn autosave_checked(
        &self,
        folder: &Path,
        retain: usize,
        check: impl Fn() -> Result<()>,
    ) -> Result<(bool, [u8; 32])> {
        let mut digest = [0; 32];
        let changed = self.write_manifest(folder, retain, check, Some(&mut digest))?;
        Ok((changed, digest))
    }

    fn write_manifest(
        &self,
        folder: &Path,
        retain: usize,
        check: impl Fn() -> Result<()>,
        digest: Option<&mut [u8; 32]>,
    ) -> Result<bool> {
        fs::create_dir_all(folder.join("assets"))?;
        let manifest = folder.join("project.json");
        let mut current = fs::File::open(&manifest).ok();
        let current_size = current
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .map(|metadata| metadata.len());
        let mut bytes =
            Vec::with_capacity(current_size.unwrap_or(128).min(16 * 1024 * 1024) as usize);
        serde_json::to_writer(&mut bytes, self)?;
        ensure!(
            bytes.len() as u64 <= DOCUMENT_LIMIT,
            "Project exceeds the 256 MiB document limit"
        );
        if let Some(digest) = digest {
            use sha2::{Digest, Sha256};
            *digest = Sha256::digest(&bytes).into();
        }
        // Each XML node adds an object and usually an array in JSON. serde_json
        // can write deeper structures than it can read. Only round-trip unusually
        // deep trees, before rotating backups or replacing the good manifest.
        fn deep(node: &Node, remaining: usize) -> bool {
            remaining == 0 || node.children.iter().any(|n| deep(n, remaining - 1))
        }
        if self
            .weapons
            .iter()
            .map(|e| &e.info)
            .chain(self.components.iter().map(|e| &e.info))
            .chain(self.metadata.iter().map(|f| &f.root))
            .any(|node| deep(node, 58))
        {
            serde_json::from_slice::<Self>(&bytes)
                .context("This metadata is too deeply nested to reopen. The existing project has not been replaced")?;
        }
        if let Some(current) = current.as_mut()
            && current_size == Some(bytes.len() as u64)
        {
            let mut buffer = [0; 64 * 1024];
            let unchanged = bytes.chunks(buffer.len()).all(|chunk| {
                let existing = &mut buffer[..chunk.len()];
                current.read_exact(existing).is_ok() && existing == chunk
            });
            if unchanged {
                check()?;
                Self::ensure_launcher(folder);
                return Ok(false);
            }
        }
        drop(current);
        if retain > 0 && manifest.is_file() {
            check()?;
            let backups = folder.join(".backups");
            fs::create_dir_all(&backups)?;
            let meta = fs::symlink_metadata(&manifest)?;
            ensure!(
                meta.is_file() && meta.len() <= DOCUMENT_LIMIT,
                "Invalid project backup"
            );
            let latest = backups.join("project-1.json");
            for i in (2..=retain).rev() {
                let previous = backups.join(format!("project-{}.json", i - 1));
                if previous.is_file() {
                    fs::rename(previous, backups.join(format!("project-{i}.json")))?;
                }
            }
            // Preserve the previous manifest during replacement where supported.

            #[cfg(windows)]
            if !latest.exists() && !latest.is_symlink() && !backups.is_symlink() {
                use std::os::windows::ffi::OsStrExt;
                let mut staged = tempfile::NamedTempFile::new_in(folder)?;
                staged.write_all(&bytes)?;
                staged.as_file().sync_all()?;
                let staged = staged.into_temp_path();
                let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
                let (dst, src, old) = (wide(&manifest), wide(&staged), wide(&latest));
                check()?;
                // SAFETY: all three paths are NUL-terminated and live throughout this call.
                if unsafe {
                    windows_sys::Win32::Storage::FileSystem::ReplaceFileW(
                        dst.as_ptr(),
                        src.as_ptr(),
                        old.as_ptr(),
                        0,
                        std::ptr::null(),
                        std::ptr::null(),
                    )
                } != 0
                {
                    Self::ensure_launcher(folder);
                    return Ok(true);
                }
                let error = std::io::Error::last_os_error();
                if !manifest.exists() && latest.is_file() {
                    fs::rename(&latest, &manifest)?;
                }
                if !matches!(error.raw_os_error(), Some(1 | 5 | 50 | 120)) {
                    return Err(error.into());
                }
            }
            let mut backup = tempfile::NamedTempFile::new_in(&backups)?;
            std::io::copy(&mut fs::File::open(&manifest)?, backup.as_file_mut())?;
            backup.as_file().sync_all()?;
            backup.persist(latest)?;
        }
        atomic_write(&manifest, &bytes, check)?;
        Self::ensure_launcher(folder);
        Ok(true)
    }

    fn ensure_launcher(folder: &Path) {
        // A pointer-free launcher. Older projects gain one on their next save.
        let launcher = folder.join("Studio.vws");
        if let Ok(mut file) = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(launcher)
        {
            let _ = std::io::Write::write_all(&mut file, b"vWeapons Studio 1\n");
        }
    }
    pub fn replace_asset(&self, folder: &Path, target: &str, source: &Path) -> Result<()> {
        asset_name(target)?;
        ensure!(self.assets.contains(target), "Asset is not in this project");
        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("");
        ensure!(
            target
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension)),
            "Choose a replacement with the same file type"
        );
        let assets = folder.join("assets");
        let mut staged = tempfile::NamedTempFile::new_in(&assets)?;
        std::io::copy(&mut fs::File::open(source)?, staged.as_file_mut())?;
        staged.as_file().sync_all()?;
        staged.persist(assets.join(target))?;
        Ok(())
    }
    pub fn add_asset(&mut self, folder: &Path, source: &Path) -> Result<String> {
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .context("Expected a UTF-8 asset filename")?;
        asset_name(name)?;
        let assets = folder.join("assets");
        fs::create_dir_all(&assets)?;
        let destination = assets.join(name);
        if let Some(tracked) = self.assets.iter().find(|a| a.eq_ignore_ascii_case(name)) {
            ensure!(
                tracked == name && same_file_contents(&assets.join(tracked), source)?,
                "Conflicting asset {name}"
            );
        } else if destination.try_exists()? {
            let existing = fs::read_dir(&assets)?
                .filter_map(|entry| entry.ok())
                .find(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(name)
                });
            if let Some(existing) = existing {
                ensure!(
                    existing.file_name() == name && same_file_contents(&existing.path(), source)?,
                    "Conflicting asset {name}"
                );
            }
        } else {
            let mut staged = tempfile::NamedTempFile::new_in(&assets)?;
            std::io::copy(&mut fs::File::open(source)?, staged.as_file_mut())?;
            staged.persist_noclobber(destination)?;
        }
        self.assets.insert(name.into());
        Ok(name.into())
    }
}

fn same_file_contents(first: &Path, second: &Path) -> Result<bool> {
    let mut first = fs::File::open(first)?;
    let mut second = fs::File::open(second)?;
    if first.metadata()?.len() != second.metadata()?.len() {
        return Ok(false);
    }
    let mut left = [0; 32768];
    let mut right = [0; 32768];
    loop {
        let count = first.read(&mut left)?;
        if count == 0 {
            return Ok(second.read(&mut right[..1])? == 0);
        }
        second.read_exact(&mut right[..count])?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
    }
}

pub(crate) fn asset_name(name: &str) -> Result<()> {
    ensure!(
        name.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-+".contains(&b))
            && !name.starts_with('.')
            && matches!(
                name.rsplit_once('.')
                    .map(|(_, ext)| ext.to_ascii_lowercase())
                    .as_deref(),
                Some("ydr" | "ytd")
            ),
        "Invalid asset filename {name}"
    );
    Ok(())
}

fn parent_or_current(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn atomic_write(path: &Path, bytes: &[u8], check: impl FnOnce() -> Result<()>) -> Result<()> {
    let mut staged =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing parent directory")?)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    check()?;
    staged.persist(path)?;
    Ok(())
}

pub fn recent_projects(file: &Path) -> Result<Vec<PathBuf>> {
    match read_document(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(err) => Err(err.into()),
    }
}

pub fn remember_project(file: &Path, folder: &Path, limit: usize) -> Result<()> {
    let folder = folder.canonicalize()?;
    let mut recent = recent_projects(file)?;
    recent.retain(|entry| entry != &folder);
    recent.insert(0, folder);
    recent.truncate(limit);
    fs::create_dir_all(parent_or_current(file))?;
    atomic_write(file, &serde_json::to_vec_pretty(&recent)?, || Ok(()))
}
