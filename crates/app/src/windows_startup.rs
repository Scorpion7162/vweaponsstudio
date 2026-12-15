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
