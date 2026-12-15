use crate::{
    BuildOptions, ExportGuide, WeaponPackProject, asset_name, resource::export_resource_name,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};

#[derive(Default)]
pub struct ExportProgress {
    cancel: AtomicBool,
    total: AtomicUsize,
    done: AtomicUsize,
}
impl ExportProgress {
    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
    }
    pub fn counts(&self) -> (usize, usize) {
        (self.done.load(Relaxed), self.total.load(Relaxed))
    }
    pub(crate) fn begin(&self, total: usize) {
        self.done.store(0, Relaxed);
        self.total.store(total, Relaxed);
    }
    pub(crate) fn check(&self) -> Result<()> {
        ensure!(!self.cancel.load(Relaxed), "Export cancelled");
        Ok(())
    }
    pub(crate) fn step(&self) -> Result<()> {
        self.check()?;
        self.done.fetch_add(1, Relaxed);
        Ok(())
    }
    pub(crate) fn copy(&self, mut src: impl Read, mut dst: impl Write) -> Result<()> {
        self.transfer(&mut src, &mut dst, None)
    }
    fn transfer(
        &self,
        mut src: impl Read,
        mut dst: impl Write,
        mut hash: Option<&mut Sha256>,
    ) -> Result<()> {
        let mut buf = [0; 64 * 1024];
        loop {
            self.check()?;
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])?;
            if let Some(h) = hash.as_mut() {
                h.update(&buf[..n]);
            }
        }
        Ok(())
    }
    fn hash(&self, path: &Path) -> Result<[u8; 32]> {
        let mut h = Sha256::new();
        self.copy(fs::File::open(path)?, &mut h)?;
        Ok(h.finalize().into())
    }
}

#[derive(Default, Clone)]
pub struct ExportSummary {
    pub bytes: u64,
    pub files: usize,
    pub issues: Vec<String>,
}
impl WeaponPackProject {
    pub fn export_summary(&self, folder: &Path) -> Result<ExportSummary> {
        let mut result = ExportSummary::default();
        let mut groups = BTreeMap::<u64, Vec<&str>>::new();
        for name in &self.assets {
            asset_name(name)?;
            let path = folder.join("assets").join(name);
            match fs::metadata(path) {
                Ok(meta) if meta.is_file() => {
                    result.bytes = result.bytes.saturating_add(meta.len());
                    result.files += 1;
                    groups.entry(meta.len()).or_default().push(name);
                }
                _ => result.issues.push(format!("Missing asset {name}")),
            }
        }
        let progress = ExportProgress::default();
        for names in groups.values().filter(|v| v.len() > 1) {
            let mut seen = BTreeMap::new();
            for &name in names {
                let hash = progress.hash(&folder.join("assets").join(name))?;
                if let Some(first) = seen.insert(hash, name) {
                    result
                        .issues
                        .push(format!("Duplicate content: {first} and {name}"));
                }
            }
        }
        Ok(result)
    }

    pub fn folder_progress(
        &self,
        folder: &Path,
        dest: &Path,
        options: BuildOptions,
        progress: &ExportProgress,
        update: bool,
    ) -> Result<ExportGuide> {
        let name = export_resource_name(dest, false)?;
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        ensure!(
            update || !dest.try_exists()?,
            "Destination exists. Use Update for a previously exported folder"
        );
        let (files, guide) = self.export_files(name, false, &options)?;
        progress.begin(files.len() + self.assets.len());
        let marker = ".vws-export.json";
        let mut previous = BTreeMap::<String, [u8; 32]>::new();
        if update {
            ensure!(
                dest.is_dir() && !dest.is_symlink(),
                "Choose a managed export folder"
            );
            let record = dest.join(marker);
            ensure!(!record.is_symlink(), "Invalid export record");
            previous = serde_json::from_slice(
                &crate::read_document(&record)
                    .context("Only folders created with managed export can be updated")?,
            )?;
            ensure!(
                previous.contains_key("fxmanifest.lua"),
                "Invalid export record"
            );
            let mut verified = 0;
            for entry in walkdir::WalkDir::new(dest).min_depth(1) {
                progress.check()?;
                let entry = entry?;
                ensure!(
                    !entry.file_type().is_symlink(),
                    "Linked files cannot be updated"
                );
                if entry.file_type().is_dir() {
                    continue;
                }
                let key = entry
                    .path()
                    .strip_prefix(dest)?
                    .to_string_lossy()
                    .replace('\\', "/");
                if key != marker {
                    ensure!(
                        previous.get(&key) == Some(&progress.hash(entry.path())?),
                        "External changes in {key}. Export a new folder to preserve them"
                    );
                    verified += 1;
                }
            }
            // Walking the destination alone cannot spot deleted files. Compare counts
            // after validating each path, without following paths from the record.
            ensure!(
                verified == previous.len(),
                "Files were removed from this export. Export a new folder to preserve external changes"
            );
        }
        let stage = tempfile::tempdir_in(parent)?;
        fs::create_dir(stage.path().join("stream"))?;
        fs::create_dir(stage.path().join("meta"))?;
        let mut record = BTreeMap::new();
        let mut write = |key: String, bytes: Option<&[u8]>, src: Option<&Path>| -> Result<()> {
            progress.step()?;
            ensure!(
                Path::new(&key)
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
                "Invalid output path"
            );
            let path = stage.path().join(&key);
            if src.is_none() {
                fs::create_dir_all(path.parent().context("Missing output directory")?)?;
            }
            let digest = if let Some(src) = src {
                if let Some(old) = previous.get(&key)
                    && progress.hash(src)? == *old
                    && fs::hard_link(dest.join(&key), &path).is_ok()
                {
                    *old
                } else {
                    let mut hash = Sha256::new();
                    progress.transfer(
                        fs::File::open(src)?,
                        fs::File::create_new(&path)?,
                        Some(&mut hash),
                    )?;
                    hash.finalize().into()
                }
            } else {
                let contents = bytes.unwrap_or_default();
                let digest = Sha256::digest(contents).into();
                if previous.get(&key) != Some(&digest)
                    || fs::hard_link(dest.join(&key), &path).is_err()
                {
                    fs::File::create_new(&path)?.write_all(contents)?;
                }
                digest
            };
            record.insert(key, digest);
            Ok(())
        };
        for (path, text) in files {
            write(path, Some(text.as_bytes()), None)?;
        }
        for asset in &self.assets {
            asset_name(asset)?;
            write(
                format!("stream/{asset}"),
                None,
                Some(&folder.join("assets").join(asset)),
            )?;
        }
        fs::write(stage.path().join(marker), serde_json::to_vec(&record)?)?;
        progress.check()?;
        if update {
            replace_directory(parent, stage.path(), dest)?;
        } else {
            publish(stage.path(), dest)?;
        }
        Ok(guide)
    }
}

// Windows briefly denies directory renames while indexers hold newly written files.
fn publish(from: &Path, to: &Path) -> Result<()> {
    for attempt in 0..=5 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e)
                if cfg!(windows)
                    && matches!(e.raw_os_error(), Some(5 | 32 | 33))
                    && attempt < 5 =>
            {
                std::thread::sleep(std::time::Duration::from_millis(20 << attempt));
            }
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Publishing {} to {}", from.display(), to.display()));
            }
        }
    }
    unreachable!()
}

fn replace_directory(parent: &Path, staged: &Path, dest: &Path) -> Result<()> {
    let backup = tempfile::Builder::new()
        .prefix(".vws-previous-")
        .tempdir_in(parent)?;
    let old = backup.path().join("resource");
    publish(dest, &old)?;
    if let Err(error) = publish(staged, dest) {
        if publish(&old, dest).is_err() {
            let path = backup.keep();
            anyhow::bail!(
                "Could not restore previous export. Backup: {}",
                path.display()
            );
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_during_transfer_stops_after_the_current_chunk() {
        struct Reader<'a>(&'a ExportProgress, usize);
        impl Read for Reader<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.1 += 1;
                if self.1 == 2 {
                    self.0.cancel();
                }
                Ok(if self.1 > 4 { 0 } else { buf.len() })
            }
        }
        let progress = ExportProgress::default();
        let mut reader = Reader(&progress, 0);
        let mut bytes = Vec::new();
        let err = progress.copy(&mut reader, &mut bytes).unwrap_err();
        assert_eq!(err.to_string(), "Export cancelled");
        assert_eq!(reader.1, 2);
        assert!(!bytes.is_empty());
    }
    #[test]
    fn publication_failure_restores_old_folder() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dest = root.path().join("managed");
        fs::create_dir(&dest)?;
        fs::write(dest.join("original"), "intact")?;
        assert!(replace_directory(root.path(), &root.path().join("missing"), &dest).is_err());
        assert_eq!(fs::read(dest.join("original"))?, b"intact");
        Ok(())
    }
}
