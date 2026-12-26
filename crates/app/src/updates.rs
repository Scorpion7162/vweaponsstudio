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
struct Update {
    version: Version,
    asset: Asset,
    hash: String,
}
#[derive(Default)]
pub struct Updates {
    pub message: String,
    pub running: bool,
    available: Option<Update>,
    staged: Option<Staged>,
}
impl Updates {
    pub fn version(&self) -> Option<String> {
        self.available.as_ref().map(|u| u.version.to_string())
    }

    fn take_ready(&mut self, failed: bool, dirty: bool, writing: bool) -> Option<Staged> {
        if failed {
            self.staged = None;
            self.message = "Update failed · Save settings before restarting.".into();
        } else if dirty || writing {
            self.message = "Saving settings before restarting…".into();
            return None;
        }
        self.running = false;
        self.staged.take()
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
        if self.busy || self.job.is_some() || self.weapon_draft.is_some() {
            self.status = "Finish the current operation or draft before updating.".into();
            cx.notify();
            return;
        }
        if let Err(error) = self.commit_input() {
            self.report(Err(error), cx);
            return;
        }
        // A new explicit attempt can retry a previously failed settings write.
        self.preferences_dirty |= self.preferences_failed;
        self.flush_preferences(cx);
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
                match result {
                    Ok(staged) => {
                        editor.updates.staged = Some(staged);
                        editor.resume_update(true, cx);
                    }
                    Err(err) => editor.update_failed(err),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn update_failed(&mut self, err: anyhow::Error) {
        self.updates.running = false;
        self.updates.message = format!("Update failed · {err}");
        self.set_error(format!("{err:#}"));
    }

    // Called after verification and again as queued settings writes finish.
    pub(super) fn resume_update(&mut self, saved: bool, cx: &mut Context<Self>) {
        if self.updates.staged.is_none() {
            return;
        }
        let failed = !saved || self.preferences_failed;
        if !failed {
            self.flush_preferences(cx);
        }
        let Some(staged) =
            self.updates
                .take_ready(failed, self.preferences_dirty, self.preferences_writing)
        else {
            return;
        };
        // Work may have started during either the download or a settings write.
        if self.busy
            || self.job.is_some()
            || self.save_pending
            || self.input.is_some()
            || self.weapon_draft.is_some()
        {
            self.update_failed(anyhow::anyhow!(
                "Save changes and finish active work before restarting"
            ));
            return;
        }
        if let Err(err) = staged.install() {
            self.update_failed(err);
            return;
        }
        if let Some((folder, _)) = &self.project {
            history::clear_session(folder);
        }
        cx.quit();
    }
}

#[cfg(test)]
mod tests {
    use super::{Asset, Staged, Update, Updates, latest, select, verify};
    use anyhow::Result;
    use sha2::{Digest, Sha256};
    use std::fs;

    #[test]
    fn restart_waits_for_every_settings_write_and_stops_on_failure() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut updates = Updates {
            running: true,
            staged: Some(Staged {
                target: dir.path().join("unused"),
                dir,
                update: Update {
                    version: "1.0.0".parse()?,
                    asset: Asset {
                        name: String::new(),
                        size: 0,
                        digest: None,
                    },
                    hash: String::new(),
                },
            }),
            ..Default::default()
        };
        for (dirty, writing) in [(true, false), (false, true), (true, true), (false, true)] {
            assert!(updates.take_ready(false, dirty, writing).is_none());
            assert!(updates.running && updates.staged.is_some());
        }
        let ready = updates.take_ready(false, false, false);
        assert!(ready.is_some() && !updates.running);
        assert!(updates.take_ready(false, false, false).is_none());

        updates.staged = ready;
        updates.running = true;
        assert!(updates.take_ready(true, false, false).is_none());
        assert!(!updates.running && updates.staged.is_none());
        assert!(updates.message.starts_with("Update failed"));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn recovery_never_relaunches_after_timeout_or_failed_restore() -> Result<()> {
        // Parse the whole script, but load only the helper functions. No installer,
        // process launch, dialog or real executable is involved.
        let dir = tempfile::tempdir()?;
        let result = super::system(r"WindowsPowerShell\v1.0\powershell.exe")
            .env("VWS_TEST_SCRIPT", include_str!("install_update.ps1"))
            .env("VWS_TEST_DIR", dir.path())
            .args(["-NoProfile", "-NonInteractive", "-Command", r#"
$ErrorActionPreference = 'Stop'
$tokens = $errors = $null
$ast = [Management.Automation.Language.Parser]::ParseInput($env:VWS_TEST_SCRIPT, [ref]$tokens, [ref]$errors)
if ($errors) { throw $errors[0].Message }
foreach ($statement in $ast.EndBlock.Statements) {
    if ($statement -is [Management.Automation.Language.FunctionDefinitionAst]) {
        . ([scriptblock]::Create($statement.Extent.Text))
    }
}
$process = [pscustomobject]@{}
$process | Add-Member ScriptMethod WaitForExit { return $false }
$exited = $false
try { $exited = Wait-EditorExit $process } catch { $reason = $_.Exception.Message }
$timeout = Get-UpdateRecovery $reason $false $exited
if (!$reason -or $timeout.Relaunch) { throw 'Expected timeout without restart' }
if (!(Wait-EditorExit $null)) { throw 'Already exited parent blocked restart' }

$backup = Join-Path $env:VWS_TEST_DIR 'previous.txt'
$target = Join-Path $env:VWS_TEST_DIR 'target.txt'
$source = Join-Path $env:VWS_TEST_DIR 'failed.txt'
$retryDelayMs = 0
[IO.File]::WriteAllText($backup, 'previous')
[IO.File]::WriteAllText($target, 'failed')
$ok = Get-UpdateRecovery 'startup failed' $true $true
if (!$ok.Relaunch -or [IO.File]::ReadAllText($target) -ne 'previous') { throw $ok.Message }

$target = Join-Path $env:VWS_TEST_DIR 'locked.txt'
$source = Join-Path $env:VWS_TEST_DIR 'discarded.txt'
$lock = [IO.File]::Create($target)
try { $failure = Get-UpdateRecovery 'startup failed' $true $true }
finally { $lock.Dispose() }
if ($failure.Relaunch -or !$failure.Message.Contains($backup) -or !$failure.Message.Contains($target) -or
    [IO.File]::ReadAllText($backup) -ne 'previous') { throw $failure.Message }
"#])
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(())
    }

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
        let mut bad_digest = release.clone();
        bad_digest["assets"][0]["digest"] = "invalid".into();
        assert!(check(&bad_digest, "0.1.0").is_err());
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
