use crate::{
    BuildOptions, ExportGuide, WeaponPackProject, asset_name, resource::export_resource_name,
};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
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
            let hashed: Result<Vec<(&str, [u8; 32])>> = names
                .par_iter()
                .map(|&name| Ok((name, progress.hash(&folder.join("assets").join(name))?)))
                .collect();
            let mut seen = BTreeMap::new();
            for (name, hash) in hashed? {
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
            previous = inspect_managed(dest, progress, false)?;
        }
        let stage = tempfile::tempdir_in(parent)?;
        fs::create_dir(stage.path().join("stream"))?;
        fs::create_dir(stage.path().join("meta"))?;
        let mut record = BTreeMap::new();
        for (key, text) in files {
            progress.step()?;
            ensure!(
                Path::new(&key)
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
                "Invalid output path"
            );
            let path = stage.path().join(&key);
            fs::create_dir_all(path.parent().context("Missing output directory")?)?;
            let contents = text.as_bytes();
            let digest = Sha256::digest(contents).into();
            if previous.get(&key) != Some(&digest) || fs::hard_link(dest.join(&key), &path).is_err()
            {
                fs::File::create_new(&path)?.write_all(contents)?;
            }
            record.insert(key, digest);
        }
        // Each asset owns a separate staging path. Keep content verification even
        // when the source has the same size and modification time as before.
        let assets: Result<Record> = self
            .assets
            .par_iter()
            .map(|asset| {
                progress.step()?;
                asset_name(asset)?;
                let key = format!("stream/{asset}");
                let path = stage.path().join(&key);
                let src = &folder.join("assets").join(asset);
                let digest = {
                    let dest_path = dest.join(&key);
                    let same_size = previous.contains_key(&key)
                        && fs::metadata(src).ok().map(|m| m.len())
                            == fs::metadata(&dest_path).ok().map(|m| m.len());
                    if same_size
                        && let Some(old) = previous.get(&key)
                        && progress.hash(src)? == *old
                        && fs::hard_link(&dest_path, &path).is_ok()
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
                };
                Ok((key, digest))
            })
            .collect();
        record.extend(assets?);
        if update && previous == record {
            ensure!(
                verify_managed(dest, progress)? == previous,
                "Resource changed during export"
            );
            progress.check()?;
            return Ok(guide);
        }
        fs::write(stage.path().join(marker), serde_json::to_vec(&record)?)?;
        progress.check()?;
        if update {
            publish_revision(folder, parent, stage.path(), dest, &previous, progress)?;
        } else {
            publish(stage.path(), dest)?;
        }
        Ok(guide)
    }
}

fn verify_managed(dest: &Path, progress: &ExportProgress) -> Result<BTreeMap<String, [u8; 32]>> {
    inspect_managed(dest, progress, true)
}
fn inspect_managed(dest: &Path, progress: &ExportProgress, verify: bool) -> Result<Record> {
    let marker = ".vws-export.json";
    ensure!(
        dest.is_dir() && !dest.is_symlink(),
        "Choose a managed export folder"
    );
    let record = dest.join(marker);
    ensure!(!record.is_symlink(), "Invalid export record");
    let previous: BTreeMap<String, [u8; 32]> = serde_json::from_slice(
        &crate::read_document(&record)
            .context("Only folders created with managed export can be updated")?,
    )?;
    ensure!(
        previous.contains_key("fxmanifest.lua"),
        "Invalid export record"
    );
    let mut directories = std::collections::BTreeSet::from(["stream", "meta"]);
    for key in previous.keys() {
        for (index, _) in key.match_indices('/') {
            directories.insert(&key[..index]);
        }
    }
    let mut to_verify = Vec::with_capacity(previous.len());
    for entry in walkdir::WalkDir::new(dest).min_depth(1) {
        progress.check()?;
        let entry = entry?;
        ensure!(
            !entry.file_type().is_symlink(),
            "Linked files cannot be updated"
        );
        let key = entry
            .path()
            .strip_prefix(dest)?
            .to_string_lossy()
            .replace('\\', "/");
        if entry.file_type().is_dir() {
            ensure!(
                directories.contains(key.as_str()),
                "Unmanaged directory {key}. Export a new folder to preserve it"
            );
            continue;
        }
        ensure!(
            entry.file_type().is_file(),
            "Unsupported resource entry {key}"
        );
        if key != marker {
            let expected_hash = previous.get(&key).with_context(|| {
                format!("External changes in {key}. Export a new folder to preserve them")
            })?;
            to_verify.push((key, entry.into_path(), *expected_hash));
        }
    }
    // Walking the destination alone cannot spot deleted files. Compare counts
    // after validating each path, without following paths from the record.
    ensure!(
        to_verify.len() == previous.len(),
        "Files were removed from this export. Export a new folder to preserve external changes"
    );
    if !verify {
        return Ok(previous);
    }
    to_verify.par_iter().try_for_each(|(key, path, expected)| {
        ensure!(
            progress.hash(path)? == *expected,
            "External changes in {key}. Export a new folder to preserve them"
        );
        Ok(())
    })?;

    Ok(previous)
}
type Record = BTreeMap<String, [u8; 32]>;
fn copy_managed(
    from: &Path,
    to: &Path,
    expected: &Record,
    archive: Option<&Path>,
    progress: &ExportProgress,
) -> Result<()> {
    let marker = ".vws-export.json";
    let mut pending = Vec::with_capacity(expected.len());
    let mut saw_marker = false;
    for item in walkdir::WalkDir::new(from).min_depth(1) {
        progress.check()?;
        let item = item?;
        let rel = item.path().strip_prefix(from)?;
        let dest = to.join(rel);
        ensure!(!item.file_type().is_symlink(), "Linked file in resource");
        if item.file_type().is_dir() {
            fs::create_dir(dest)?;
        } else {
            ensure!(item.file_type().is_file(), "Unsupported resource entry");
            let key = rel.to_string_lossy().replace('\\', "/");
            if key == marker {
                progress.copy(fs::File::open(item.path())?, fs::File::create_new(&dest)?)?;
                let copied_record: Record = serde_json::from_slice(&crate::read_document(&dest)?)?;
                ensure!(&copied_record == expected, "Export changed while copying");
                saw_marker = true;
            } else {
                pending.push((key, rel.to_owned(), dest));
            }
        }
    }
    // Create directories and validate the complete entry count before copying.
    let copied = pending.len();
    ensure!(
        saw_marker && copied == expected.len(),
        "Export changed while copying"
    );
    pending.par_iter().try_for_each(|(key, rel, dest)| {
        progress.check()?;
        let source = from.join(rel);
        // Share only between archives. A live export may be modified in place.
        if let Some(archive) = archive
            && key.starts_with("stream/")
            && rel.components().count() == 2
        {
            let old = archive.join(rel);
            if !archive.is_symlink()
                && !archive.join("stream").is_symlink()
                && !old.is_symlink()
                && old.is_file()
                && fs::hard_link(&old, dest).is_ok()
            {
                if expected.get(key) == Some(&progress.hash(dest)?) {
                    return Ok(());
                }
                fs::remove_file(dest)?;
            }
        }
        let mut hash = Sha256::new();
        progress.transfer(
            fs::File::open(source)?,
            fs::File::create_new(dest)?,
            Some(&mut hash),
        )?;
        let digest: [u8; 32] = hash.finalize().into();
        ensure!(
            expected.get(key) == Some(&digest),
            "Export changed while copying"
        );
        Ok(())
    })
}
fn history_path(folder: &Path, dest: &Path) -> Result<std::path::PathBuf> {
    let key = Sha256::digest(dest.canonicalize()?.as_os_str().as_encoded_bytes());
    Ok(folder.join(".export-history").join(format!("{key:x}")))
}
fn publish_revision(
    folder: &Path,
    parent: &Path,
    stage: &Path,
    dest: &Path,
    previous: &Record,
    progress: &ExportProgress,
) -> Result<()> {
    let history = history_path(folder, dest)?;
    ensure!(
        !folder.canonicalize()?.starts_with(dest.canonicalize()?),
        "Cannot archive a resource containing the project"
    );
    fs::create_dir_all(&history)?;
    ensure!(
        !history.canonicalize()?.starts_with(dest.canonicalize()?),
        "Unsafe archive location"
    );
    let mut revisions = fs::read_dir(&history)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            (entry.file_type().ok()?.is_dir()
                && entry.file_name().to_str()?.starts_with("revision-")
                && path.join("resource/.vws-export.json").is_file())
            .then_some((entry.metadata().ok()?.modified().ok()?, path))
        })
        .collect::<Vec<_>>();
    revisions.sort_unstable();
    let archive = revisions.last().map(|(_, p)| p.join("resource"));
    let tmp = tempfile::Builder::new()
        .prefix("revision-")
        .tempdir_in(history)?;
    let saved = tmp.path().join("resource");
    fs::create_dir(&saved)?;
    copy_managed(dest, &saved, previous, archive.as_deref(), progress)?;
    // A shared file can change during staging. Recheck before replacing any user files.
    ensure!(
        &verify_managed(dest, progress)? == previous,
        "Resource changed during export"
    );
    progress.check()?;
    replace_directory(parent, stage, dest)?;
    let _ = tmp.keep();
    // Retain five managed revisions. Leave foreign files and altered backups alone.
    for (_, path) in revisions.into_iter().rev().skip(4) {
        let resource = path.join("resource");
        if verify_managed(&resource, progress).is_ok() {
            let _ = fs::remove_dir_all(resource);
            let _ = fs::remove_dir(path);
        }
    }
    Ok(())
}
pub fn rollback_export(folder: &Path, dest: &Path, progress: &ExportProgress) -> Result<()> {
    let history = history_path(folder, dest)?;
    let mut sources = vec![];
    for entry in fs::read_dir(&history).context("No previous export found")? {
        let e = entry?;
        if e.file_type()?.is_dir()
            && e.file_name().to_string_lossy().starts_with("revision-")
            && e.path().join("resource/.vws-export.json").is_file()
        {
            sources.push((e.metadata()?.modified()?, e.path().join("resource")));
        }
    }
    let current = verify_managed(dest, progress)?;
    sources.sort_unstable();
    let parent = dest.parent().context("Missing resource parent")?;
    for (_, source) in sources.into_iter().rev() {
        let prior = verify_managed(&source, progress)?;
        // Older builds could leave duplicate revisions after a failed or unchanged update.
        if prior == current {
            continue;
        }
        let stage = tempfile::tempdir_in(parent)?;
        copy_managed(&source, stage.path(), &prior, None, progress)?;
        return publish_revision(folder, parent, stage.path(), dest, &current, progress);
    }
    anyhow::bail!("No different previous export found")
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
