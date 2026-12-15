pub fn startup_log_path() -> std::path::PathBuf {
    super::recent_file()
        .and_then(|p| p.parent().map(|d| d.join("diagnostics.log")))
        .unwrap_or_else(|| std::env::temp_dir().join("vweapons-studio-portable-launch.log"))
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
        default(panic);
    }));
}
