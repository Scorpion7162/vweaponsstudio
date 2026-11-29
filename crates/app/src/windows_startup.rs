use anyhow::{Context, Result};

pub fn check() -> Result<()> {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory5,
    };

    // Exercise the Windows interfaces used by GPUI before its generic startup dialog.
    unsafe {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            .context("Create DirectWrite 5 factory (requires Windows 10 version 1703 or newer)")?;
        let loader = factory
            .CreateInMemoryFontFileLoader()
            .context("Create DirectWrite in-memory font loader")?;
        factory
            .RegisterFontFileLoader(&loader)
            .context("Register DirectWrite font loader")?;
        let result = (|| {
            let mut system_fonts = None;
            factory
                .GetSystemFontCollection(false, &mut system_fonts, true)
                .context("Load Windows system font collection")?;
            system_fonts.context("Windows returned no system font collection")?;
            let builder = factory
                .CreateFontSetBuilder()
                .context("Create DirectWrite font-set builder")?;
            let fonts = builder
                .CreateFontSet()
                .context("Create DirectWrite custom font set")?;
            factory
                .CreateFontCollectionFromFontSet(&fonts)
                .context("Create DirectWrite custom font collection")?;
            Ok(())
        })();
        let unregister = factory
            .UnregisterFontFileLoader(&loader)
            .context("Unregister DirectWrite font loader");
        result.and(unregister)
    }
}

pub fn startup_log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("vweapons-studio-portable-launch.log")
}

pub fn log_startup(stage: &str) {
    use std::io::Write;
    if let Ok(mut log) = std::fs::OpenOptions::new()
        .append(true)
        .open(startup_log_path())
    {
        let _ = writeln!(log, "{stage}");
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
    let _ = std::fs::write(
        startup_log_path(),
        format!(
            "vWeapons Studio {} ({mode})\nExecutable: {location}\nSize: {size} bytes\nLaunch time: {:?}\n",
            env!("CARGO_PKG_VERSION"),
            std::time::SystemTime::now()
        ),
    );
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log_startup(&panic.to_string());
        default(panic);
    }));
}

pub fn attach_cli_console() {
    use windows::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // Keep redirected handles intact for script and MCP callers.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_ok_and(|handle| handle.is_invalid()) {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
