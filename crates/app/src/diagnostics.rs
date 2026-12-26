pub fn startup_log_path() -> std::path::PathBuf {
    super::recent_file()
        .and_then(|p| p.parent().map(|d| d.join("diagnostics.log")))
        .unwrap_or_else(|| std::env::temp_dir().join("vweapons-studio-portable-launch.log"))
}

pub fn log_error(message: &str) {
    use std::sync::{OnceLock, mpsc};
    static LOG: OnceLock<mpsc::SyncSender<String>> = OnceLock::new();
    let sender = LOG.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<String>(64);
        std::thread::spawn(move || {
            for message in rx {
                log_startup(&message);
            }
        });
        tx
    });
    let _ = sender.try_send(message.to_owned());
}
pub fn log_startup(stage: &str) {
    use std::io::Write;
    if let Ok(mut log) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(startup_log_path())
    {
        let _ = writeln!(log, "{:?} {stage}", std::time::SystemTime::now());
    }
}

pub fn record_startup_panic() {
    let mode = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let executable = std::env::current_exe().ok();
    let location = executable
        .as_deref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "unknown".into());
    let size = executable
        .and_then(|path| std::fs::metadata(path).ok())
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let path = startup_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if path.metadata().is_ok_and(|m| m.len() > 2_000_000) {
        let _ = std::fs::rename(&path, path.with_extension("previous.log"));
    }
    log_startup(&format!(
        "vWeapons Studio {} ({mode}) | {location} | {size} bytes",
        env!("CARGO_PKG_VERSION")
    ));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log_startup(&format!(
            "{panic}\n{}",
            std::backtrace::Backtrace::force_capture()
        ));
        let line = panic.location().map_or(0, |location| location.line());
        let _ = std::fs::write(
            startup_log_path().with_file_name("last-panic.json"),
            redacted_report(line).to_string(),
        );
        default(panic);
    }));
}

// Never include panic text, paths, project data, backtraces or machine identifiers.
fn redacted_report(line: u32) -> serde_json::Value {
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "line": line,
    })
}
impl super::Editor {
    pub fn crash_report(&mut self) -> anyhow::Result<()> {
        use anyhow::{Context as _, ensure};
        let path = startup_log_path().with_file_name("last-panic.json");
        let f = std::fs::File::open(path).context("No recorded panic report available")?;
        ensure!(f.metadata()?.len() < 1024, "Invalid crash report");
        let data: serde_json::Value = serde_json::from_reader(f)?;
        let line = data["line"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .context("Missing location")?;
        let report = redacted_report(line);
        ensure!(data == report, "No matching report for this build");
        let report = report.to_string();
        let url = std::env::var("VWS_CRASH_ENDPOINT").ok().filter(|u| {
            u.starts_with("https://")
                && !u.contains(['@', '?', '#', '{', '}', '[', ']'])
                && !u.contains(char::is_whitespace)
        });
        self.pick(
            move || {
                if let Some(url)=url {
                    let message=format!(
                        "Send this report to {url}?\n\n{report}\n\nThe server can see your IP address. No project data is included."
                    );
                    let answer=rfd::MessageDialog::new()
                        .set_title("Share crash report")
                        .set_description(message)
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show();
                    return (answer==rfd::MessageDialogResult::Yes).then_some((Some(url),None,report));
                }
                rfd::FileDialog::new()
                    .set_file_name("studio-crash.json")
                    .save_file()
                    .map(|path|(None,Some(path),report))
            },
            |e,(url,path,report)|{
                e.job=Some(Box::new(move||{
                    let message=if let Some(url)=url{
                        send_report(&url,&report)?;
                        "Crash report sent"
                    } else {
                        use std::io::Write as _;
                        std::fs::File::create_new(path.context("No report destination")?)?
                            .write_all(report.as_bytes())?;
                        "Redacted crash report saved"
                    };
                    Ok(super::JobResult::DialogCompleted(Box::new(move|e|{
                        e.status=message.into();
                        Ok(())
                    })))
                }));
                Ok(())
            }
        )
    }
}
fn report_command(url: &str, report: &str) -> std::process::Command {
    #[cfg(windows)]
    let mut curl = super::updates::system("curl.exe");
    #[cfg(not(windows))]
    let mut curl = std::process::Command::new("/usr/bin/curl");
    // Consent covers one endpoint. Discard its response body and read only curl's status.
    curl.args([
        "-q",
        "--silent",
        "--fail",
        "--no-location",
        "--globoff",
        "--proto",
        "=https",
        "--max-time",
        "10",
        "--output",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
        "--write-out",
        "%{http_code}",
        "--header",
        "Content-Type: application/json",
        "--data-binary",
        report,
        "--url",
        url,
    ]);
    curl
}
fn check_report_response(success: bool, status: &[u8]) -> anyhow::Result<()> {
    anyhow::ensure!(
        success && matches!(status, [b'2', b'0'..=b'9', b'0'..=b'9']),
        "Report submission failed"
    );
    Ok(())
}
fn send_report(url: &str, report: &str) -> anyhow::Result<()> {
    let result = report_command(url, report).output()?;
    check_report_response(result.status.success(), &result.stdout)
}
#[test]
fn upload_requires_success_at_the_consented_endpoint() {
    let url = "https://example.invalid/reports";
    let cmd = report_command(url, "{}");
    let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
    assert_eq!(args[0], "-q");
    assert!(args.contains(&"--no-location"));
    assert!(args.ends_with(&["--url", url]));
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--write-out", "%{http_code}"])
    );
    for code in [b"200", b"204", b"299"] {
        assert!(check_report_response(true, code).is_ok());
    }
    for code in [
        b"000", b"199", b"300", b"302", b"307", b"400", b"503", b"2xx",
    ] {
        assert!(check_report_response(true, code).is_err());
    }
    assert!(check_report_response(false, b"200").is_err());
    assert!(check_report_response(true, b"").is_err());
}
#[test]
fn crash_record_only_contains_allowlisted_fields() {
    let data = redacted_report(102);
    assert_eq!(data.as_object().unwrap().len(), 4);
    assert_eq!(data["line"], 102);
    assert_eq!(data["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(data["os"], std::env::consts::OS);
    assert_eq!(data["arch"], std::env::consts::ARCH);
}
