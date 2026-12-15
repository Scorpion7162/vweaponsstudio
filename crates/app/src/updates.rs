use super::*;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, process::Command};
const REPO: &str = "Scorpion7162/vweaponsstudio";
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize, Clone)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}
#[derive(Clone)]
pub struct Update {
    version: Version,
    asset: Asset,
    hash: String,
}
#[derive(Default)]
pub struct Updates {
    pub message: String,
    pub running: bool,
    pub available: Option<Update>,
}
impl Updates {
    pub fn version(&self) -> Option<String> {
        self.available.as_ref().map(|u| u.version.to_string())
    }
}
fn select(data: &[u8], current: &str) -> Result<Option<Update>> {
    let release: Release = serde_json::from_slice(data)?;
    let version = Version::parse(
        release
            .tag_name
            .strip_prefix('v')
            .context("Unexpected release tag")?,
    )?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || version <= Version::parse(current)?
    {
        return Ok(None);
    }
    ensure!(version.build.is_empty(), "Unsupported release tag");
    let name = format!("vweapons-studio-v{version}-windows-x64.exe");
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .context("Windows release package missing")?;
    ensure!(
        (1024..=256 * 1024 * 1024).contains(&asset.size),
        "Invalid download size"
    );
    let hash = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .context("Release checksum missing")?
        .to_owned();
    ensure!(
        hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid release checksum"
    );
    Ok(Some(Update {
        version,
        asset,
        hash,
    }))
}
pub(super) fn system(tool: &str) -> Command {
    let mut cmd = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32")
            .join(tool),
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.env_remove("PSModulePath");
    cmd
}
fn get(url: &str, path: &Path, max: u64) -> Result<()> {
    let status = system("curl.exe")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "8",
            "--max-time",
            if max <= 2097152 { "15" } else { "180" },
            "--max-filesize",
            &max.to_string(),
            "--user-agent",
            concat!("vWeaponsStudio/", env!("CARGO_PKG_VERSION")),
            "--output",
        ])
        .arg(path)
        .arg(url)
        .status()?;
    ensure!(
        status.success() && path.metadata()?.len() <= max,
        "GitHub download unavailable"
    );
    Ok(())
}
fn latest(current: &str) -> Result<Option<Update>> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("release.json");
    get(
        &format!("https://api.github.com/repos/{REPO}/releases/latest"),
        &file,
        2097152,
    )?;
    select(&std::fs::read(file)?, current)
}
fn verify(path: &Path, update: &Update) -> Result<()> {
    ensure!(
        path.metadata()?.len() == update.asset.size,
        "Incomplete download"
    );
    let mut file = std::fs::File::open(path)?;
    let mut sha = Sha256::new();
    std::io::copy(&mut file, &mut sha)?;
    ensure!(
        format!("{:x}", sha.finalize()).eq_ignore_ascii_case(&update.hash),
        "Update checksum mismatch"
    );
    Ok(())
}
struct Staged {
    dir: tempfile::TempDir,
    update: Update,
    target: PathBuf,
}
impl Staged {
    fn download(update: Update, target: PathBuf) -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix(".vws-update-")
            .tempdir_in(target.parent().context("Missing installation directory")?)
            .context("The app folder is not writable")?;
        let file = dir.path().join("new.exe");
        get(
            &format!(
                "https://github.com/{REPO}/releases/download/v{}/{}",
                update.version, update.asset.name
            ),
            &file,
            update.asset.size,
        )?;
        verify(&file, &update)?;
        Ok(Self {
            dir,
            update,
            target,
        })
    }
    fn command(&self) -> Command {
        let mut cmd = system(r"WindowsPowerShell\v1.0\powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("install_update.ps1"),
        ])
        .env("VWS_TARGET", &self.target)
        .env("VWS_SOURCE", self.dir.path().join("new.exe"))
        .env("VWS_BACKUP", self.dir.path().join("previous.exe"))
        .env("VWS_DIGEST", &self.update.hash)
        .env_remove("VWS_PARENT");
        cmd
    }
    fn install(self) -> Result<()> {
        self.command()
            .env("VWS_PARENT", std::process::id().to_string())
            .spawn()?;
        let _ = self.dir.keep();
        Ok(())
    }
}
impl Editor {
    pub fn check_updates(&mut self, cx: &mut Context<Self>, manual: bool) {
        if self.updates.running {
            return;
        }
        if !cfg!(all(windows, target_arch = "x86_64")) {
            if manual {
                cx.open_url("https://github.com/Scorpion7162/vweaponsstudio/releases/latest");
            }
            return;
        }
        self.updates.running = true;
        self.updates.message = "Checking GitHub…".into();
        let task = cx.background_spawn(async { latest(env!("CARGO_PKG_VERSION")) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |editor, cx| {
                editor.updates.running = false;
                match result {
                    Ok(candidate) => {
                        editor.updates.available = candidate;
                        editor.updates.message = editor.updates.version().map_or_else(
                            || "Up to date".into(),
                            |v| format!("Version {v} available"),
                        );
                    }
                    Err(e) => {
                        editor.updates.message = "Could not check GitHub. Retry below.".into();
                        if manual {
                            editor.set_error(e.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn update_now(&mut self, cx: &mut Context<Self>) {
        let Some(update) = self.updates.available.clone() else {
            return;
        };
        if self.updates.running {
            return;
        }
        if self.busy || self.job.is_some() || self.weapon_draft.is_some() || self.input.is_some() {
            self.status = "Finish the current operation or draft before updating.".into();
            cx.notify();
            return;
        }
        if self.save_pending {
            self.save_immediately = true;
            self.start_job(cx);
        }
        self.updates.running = true;
        self.updates.message = "Downloading and verifying…".into();
        let task =
            cx.background_spawn(async move { Staged::download(update, std::env::current_exe()?) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |editor, cx| {
                editor.updates.running = false;
                let outcome = result.and_then(|staged| {
                    ensure!(
                        !editor.busy
                            && editor.job.is_none()
                            && !editor.save_pending
                            && editor.input.is_none()
                            && editor.weapon_draft.is_none(),
                        "Save changes and finish active work before restarting"
                    );
                    staged.install()?;
                    if let Some((folder, _)) = &editor.project {
                        history::clear_session(folder);
                    }
                    cx.quit();
                    Ok(())
                });
                if let Err(err) = outcome {
                    editor.updates.message = format!("Update failed · {err}");
                    editor.set_error(format!("{err:#}"));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Asset, Staged, Update, latest, select, verify};
    use anyhow::Result;
    use sha2::{Digest, Sha256};
    use std::fs;
    #[test]
    fn stable_versions_only() -> Result<()> {
        let mut release = serde_json::json!({"tag_name":"v0.10.0","draft":false,"prerelease":false,"assets":[{"name":"vweapons-studio-v0.10.0-windows-x64.exe","digest":format!("sha256:{}","a".repeat(64)),"size":10000}]});
        let check = |r: &serde_json::Value, current| select(r.to_string().as_bytes(), current);
        assert!(check(&release, "0.9.8")?.is_some());
        assert!(check(&release, "0.10.0")?.is_none());
        assert!(check(&release, "1.0.0")?.is_none());
        release["draft"] = true.into();
        assert!(check(&release, "0.1.0")?.is_none());
        release["draft"] = false.into();
        release["prerelease"] = true.into();
        assert!(check(&release, "0.1.0")?.is_none());
        release["prerelease"] = false.into();
        release["assets"][0]["digest"] = "invalid".into();
        assert!(check(&release, "0.1.0").is_err());
        release["assets"][0]["name"] = "../wrong.exe".into();
        assert!(check(&release, "0.1.0").is_err());
        assert!(select(b"offline", "0.1.0").is_err());
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "uses the GitHub API and downloads a release into a disposable directory"]
    fn live_release() -> Result<()> {
        let update = latest("0.0.0")?.expect("published release");
        let folder = tempfile::tempdir()?;
        let staged = Staged::download(update, folder.path().join("studio.exe"))?;
        let file = staged.dir.path().join("new.exe");
        verify(&file, &staged.update)?;
        let mut corrupt = staged.update.clone();
        corrupt.hash = "0".repeat(64);
        assert!(verify(&file, &corrupt).is_err());
        fs::write(&file, b"truncated")?;
        assert!(verify(&file, &staged.update).is_err());
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires VWS_TEST_EXE"]
    fn replace_and_rollback() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let target = folder.path().join("studio with spaces.exe");
        let good = fs::read(std::env::var_os("VWS_TEST_EXE").unwrap())?;
        fs::write(&target, b"previous")?;
        let bad = fs::read(r"C:\Windows\System32\where.exe")?;
        for (bytes, expected) in [(good.as_slice(), true), (bad.as_slice(), false)] {
            let dir = tempfile::tempdir_in(folder.path())?;
            fs::write(dir.path().join("new.exe"), bytes)?;
            let update = Update {
                version: "1.0.0".parse()?,
                hash: format!("{:x}", Sha256::digest(bytes)),
                asset: Asset {
                    name: "new.exe".into(),
                    size: bytes.len() as u64,
                    digest: None,
                },
            };
            let staged = Staged {
                dir,
                update,
                target: target.clone(),
            };
            assert_eq!(staged.command().status()?.success(), expected);
            assert_eq!(fs::read(&target)?, good);
        }
        Ok(())
    }
}
