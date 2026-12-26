use anyhow::{Context, Result};
use windows::Win32::{
    Foundation::HANDLE,
    System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    },
};

pub fn check() -> Result<()> {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory5,
    };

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
    attach_if_missing(
        |kind| unsafe { GetStdHandle(kind) },
        || unsafe { AttachConsole(ATTACH_PARENT_PROCESS) },
        |kind, handle| unsafe {
            let _ = SetStdHandle(kind, handle);
        },
    );
}

fn attach_if_missing(
    get: impl Fn(STD_HANDLE) -> windows::core::Result<HANDLE>,
    attach: impl FnOnce() -> windows::core::Result<()>,
    mut restore: impl FnMut(STD_HANDLE, HANDLE),
) {
    // GetStdHandle maps both NULL and INVALID_HANDLE_VALUE to Err.
    if get(STD_OUTPUT_HANDLE).is_ok() {
        return;
    }
    // Attaching can also replace a script's stdin or stderr.
    let inherited = [STD_INPUT_HANDLE, STD_ERROR_HANDLE].map(|kind| (kind, get(kind)));
    if attach().is_ok() {
        for (kind, handle) in inherited {
            if let Ok(handle) = handle {
                restore(kind, handle);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn console_fallback_preserves_redirected_streams() {
    let pipe = HANDLE(std::ptr::dangling_mut());
    attach_if_missing(
        |_| Ok(pipe),
        || panic!("redirected stdout must be left alone"),
        |_, _| unreachable!(),
    );

    let mut restored = Vec::new();
    attach_if_missing(
        |kind| {
            if kind == STD_OUTPUT_HANDLE {
                Err(windows::core::Error::empty())
            } else {
                Ok(pipe)
            }
        },
        || Ok(()),
        |kind, handle| restored.push((kind, handle)),
    );
    assert_eq!(
        restored,
        [(STD_INPUT_HANDLE, pipe), (STD_ERROR_HANDLE, pipe)]
    );
}
