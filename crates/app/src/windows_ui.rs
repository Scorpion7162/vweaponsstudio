//! Runs in an isolated process so GPUI owns its event loop and all settings are temporary.
#[path = "../../core/tests/common/mod.rs"]
mod common;
use super::{Drawer, Editor, Menu, history, launch};
use anyhow::{Context as _, Result, ensure};
use gpui::Context;
use std::{fs, path::Path, process::Command, time::Duration};
use vweapons_core::{Archetype, WeaponPackProject};

#[test]
#[ignore = "requires an interactive Windows session"]
fn editor_smoke() -> Result<()> {
    if std::env::var_os("VWS_UI_CHILD").is_some() {
        return launch(None);
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut p = WeaponPackProject::new("smoke");
    p.add_base_weapon("WEAPON_QA", Archetype::Pistol, None, "demo", vec![])?;
    common::preview_assets(&root.join("project/assets"), false)?;
    p.assets.extend(["sample.ydr".into(), "sample.ytd".into()]);
    p.weapons[0].assets = vec!["sample.ydr".into(), "sample.ytd".into()];
    p.save(&root.join("project"))?;
    let settings = root.join("vWeaponsStudio");
    fs::create_dir_all(&settings)?;
    fs::write(
        settings.join("session.json"),
        serde_json::to_vec(&root.join("project"))?,
    )?;
    fs::write(root.join("unsupported.meta"), "<Unknown/>")?;
    fs::create_dir(root.join("damaged"))?;
    fs::write(root.join("damaged/project.json"), "{invalid")?;
    fs::copy(
        root.join("project/assets/sample.ytd"),
        root.join("additional.ytd"),
    )?;
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "windows_ui::editor_smoke",
            "--nocapture",
        ])
        .env("VWS_UI_CHILD", "1")
        .env("LOCALAPPDATA", root)
        .env("TEMP", root)
        .env("TMP", root)
        .current_dir(root)
        .spawn()?;
    let mut handled = std::collections::BTreeSet::new();
    let cycles = dialog_cycles();
    for _ in 0..600 + cycles * 100 {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success() && root.join("passed").exists(),
                "Editor smoke failed: {status}"
            );
            ensure!(
                handled.len() == 5 + cycles * 6,
                "Expected {} dialogs, observed {}",
                5 + cycles * 6,
                handled.len()
            );
            eprintln!(
                "Verified {} native dialogs across {cycles} export and browse cycles",
                handled.len()
            );
            return Ok(());
        }
        // Drive only the isolated test process. Never send global keyboard or mouse events.
        for dialog in windows_dialogs(child.id()) {
            let Some(step) = fs::read_to_string(root.join("stage"))
                .ok()
                .and_then(|s| s.parse::<usize>().ok())
            else {
                continue;
            };
            if handled.contains(&step) {
                continue;
            }
            if step == 22 {
                // Accept the default filename in the isolated folder. Replacing
                // its text while the shell initializes can select another path.
                if !accept_save(dialog) {
                    continue;
                }
            } else if step < 31 {
                if !matches!(step, 9..=12) {
                    continue;
                }
                // SAFETY: WM_CLOSE carries no pointers and targets a dialog found in the test process.
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                        Some(dialog),
                        0x10,
                        Default::default(),
                        Default::default(),
                    );
                }
            } else {
                let cycle = (step - 31) / 6;
                let file = match (step - 31) % 6 {
                    0 => format!("published_{cycle}"),
                    1 => format!("archive_{cycle}.zip"),
                    2 => "additional.ytd".to_string(),
                    3 => "unsupported.meta".to_string(),
                    4 => "damaged/project.json".to_string(),
                    _ => "project/project.json".to_string(),
                };
                // Let the shell finish applying its initial folder and filename.
                std::thread::sleep(Duration::from_millis(300));
                if !choose(dialog, &root.join(file.replace('/', "\\"))) {
                    continue;
                }
            }
            handled.insert(step);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    anyhow::bail!(
        "Editor smoke timed out at step {:?}",
        fs::read_to_string(root.join("stage"))
    )
}

fn dialog_cycles() -> usize {
    std::env::var("VWS_DIALOG_CYCLES")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 30)
}

fn accept_save(dialog: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::Foundation::WPARAM;
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows::Win32::UI::WindowsAndMessaging::{GetDlgItem, PostMessageW, WM_COMMAND};
    // SAFETY: the smoke child owns this dialog. IDOK carries no pointers.
    unsafe {
        GetDlgItem(Some(dialog), 1).is_ok_and(|button| IsWindowEnabled(button).as_bool())
            && PostMessageW(Some(dialog), WM_COMMAND, WPARAM(1), Default::default()).is_ok()
    }
}

fn choose(dialog: windows::Win32::Foundation::HWND, path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    };
    unsafe extern "system" fn find(hwnd: HWND, param: LPARAM) -> windows::core::BOOL {
        let mut buf = [0u16; 32];
        // SAFETY: EnumChildWindows supplies the HWND and a live, exclusive Option<HWND> for this synchronous callback. Both class reads use the stack buffer length.
        unsafe {
            if IsWindowVisible(hwnd).as_bool()
                && GetClassNameW(hwnd, &mut buf) == 4
                && buf[..4].iter().copied().eq("Edit".encode_utf16())
                && let Ok(parent) = GetParent(hwnd)
                && GetClassNameW(parent, &mut buf) == 8
                && buf[..8].iter().copied().eq("ComboBox".encode_utf16())
            {
                *(param.0 as *mut Option<HWND>) = Some(hwnd);
                return windows::core::BOOL(0);
            }
        }
        windows::core::BOOL(1)
    }
    let mut edit: Option<HWND> = None;
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: Enumeration returns before edit leaves scope. WM_SETTEXT uses a terminated UTF-16 buffer for the synchronous message.
    unsafe {
        let _ = EnumChildWindows(
            Some(dialog),
            Some(find),
            LPARAM((&mut edit as *mut Option<HWND>) as isize),
        );
        let Some(edit) = edit else {
            return false;
        };
        let mut result = 0;
        if SendMessageTimeoutW(
            edit,
            WM_SETTEXT,
            WPARAM(0),
            LPARAM(name.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1500,
            Some(&mut result),
        )
        .0 == 0
            || result == 0
        {
            return false;
        }
        PostMessageW(Some(dialog), WM_COMMAND, WPARAM(1), LPARAM(0)).is_ok()
    }
}

fn windows_dialogs(pid: u32) -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    };
    struct State {
        pid: u32,
        dialogs: Vec<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> windows::core::BOOL {
        // SAFETY: EnumWindows invokes callbacks serially with the unique State pointer supplied below.
        let state = unsafe { &mut *(param.0 as *mut State) };
        let mut pid = 0;
        let mut class = [0u16; 32];
        // SAFETY: The enumerated HWND is queried with writable stack storage for the PID and class.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == state.pid
                && IsWindowVisible(hwnd).as_bool()
                && GetClassNameW(hwnd, &mut class) == 6
                && class[..6] == [35, 51, 50, 55, 55, 48]
            {
                state.dialogs.push(hwnd);
            }
        }
        windows::core::BOOL(1)
    }
    let mut state = State {
        pid,
        dialogs: vec![],
    };
    // SAFETY: The callback only borrows state during this synchronous enumeration.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&mut state as *mut State) as isize));
    }
    state.dialogs
}

thread_local! {
    pub(super) static SLIDER_BOUNDS:std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>=const {std::cell::Cell::new(None)};
    pub(super) static SLIDER_VALUE:std::cell::RefCell<Option<String>>=const {std::cell::RefCell::new(None)};
}

pub(super) fn drive(handle: gpui::AnyWindowHandle, cx: &mut Context<Editor>) {
    cx.spawn(async move |this, cx| {
        let root = std::env::current_dir().unwrap();
        let mut stage = 0;
        // Optional idle windows for comparing settled memory and handle counts.
        let settle = std::env::var("VWS_DIALOG_SETTLE_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
            .min(15_000);
        let mut last_pause = 0;
        let mut screenshot_started = false;
        use super::visual::Panel::*;
        let mut panels = [Some(Appearance), Some(Meshes), Some(Performance), None].into_iter();
        let mut input_stage = 0;
        let mut pane_click = None;
        let mut slider_sent = std::time::Instant::now();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            if settle > 0
                && stage != last_pause
                && (stage == 37 || stage == 31 + 6 * dialog_cycles())
                && this.update(cx, |e, _| !e.busy).unwrap()
            {
                last_pause = stage;
                eprintln!("Settling after {} dialog cycles", (stage - 31) / 6);
                cx.background_executor()
                    .timer(Duration::from_millis(settle))
                    .await;
            }
            if input_stage < 15 {
                if !this
                    .update(cx, |e, _| !e.busy && e.project.is_some())
                    .unwrap()
                {
                    continue;
                }
                if input_stage == 6 {
                    this.update(cx, |e, _| {
                        assert!(e.input.is_none() && e.selection.weapon_filter == "azxc")
                    })
                    .unwrap();
                }
                if matches!(input_stage, 12..=14) {
                    let ready = match input_stage {
                        12 => SLIDER_VALUE.with_borrow(|v| v.as_deref() == Some("0")),
                        13 => SLIDER_VALUE.with_borrow(|v| v.as_deref() == Some("100")),
                        _ => this
                            .update(cx, |e, _| {
                                e.stat_drag.is_none()
                                    && e.entry()
                                        .and_then(|n| n.child("Damage"))
                                        .and_then(|n| n.attr("value"))
                                        == Some("100")
                            })
                            .unwrap(),
                    };
                    if !ready {
                        if slider_sent.elapsed() > Duration::from_secs(5) {
                            this.update(cx, |e, _| {
                                eprintln!(
                                    "State {:?} {:?} {} {}",
                                    SLIDER_BOUNDS.get(),
                                    e.input.is_some(),
                                    e.stat_drag.is_some(),
                                    e.dialogs.menu.is_some()
                                )
                            })
                            .unwrap();
                            eprintln!(
                                "Slider stage {input_stage} failed, last displayed value {:?}",
                                SLIDER_VALUE.take()
                            );
                            std::process::exit(1);
                        }
                        continue;
                    }
                }
                if input_stage == 11
                    && !this
                        .update(cx, |e, _| e.panes.width[0] > 0. && e.panes.width[1] > 0.)
                        .unwrap()
                {
                    if slider_sent.elapsed() > Duration::from_secs(5) {
                        eprintln!("Layout did not restore");
                        std::process::exit(1);
                    }
                    continue;
                }
                let click = match input_stage {
                    3 => Some(
                        this.update(cx, |e, _| e.input.as_ref().unwrap().test_position(1))
                            .unwrap(),
                    ),
                    8 => Some(
                        this.update(cx, |e, _| {
                            assert_eq!(e.panes.width[1], 0.);
                            e.panes
                                .inspector_toggle
                                .get()
                                .expect("Inspector toggle must be visible")
                        })
                        .unwrap(),
                    ),
                    11..=13 => {
                        let b = SLIDER_BOUNDS
                            .get()
                            .expect("First slider must have been drawn");
                        slider_sent = std::time::Instant::now();
                        Some(if input_stage == 11 {
                            gpui::point(b.left() + gpui::px(5.), b.center().y)
                        } else {
                            b.center()
                        })
                    }
                    _ => None,
                };
                handle
                    .update(cx, |_, window, cx| {
                        if input_stage == 0 {
                            window.resize(gpui::size(gpui::px(920.), gpui::px(550.)));
                        }
                        if input_stage == 10 {
                            slider_sent = std::time::Instant::now();
                            window.resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
                        }
                        let click = if input_stage == 5 {
                            Some(gpui::point(
                                gpui::px(20.),
                                window.viewport_size().height - gpui::px(10.),
                            ))
                        } else {
                            click
                        };
                        if let Some(position) = click {
                            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                            use windows::Win32::{
                                Foundation::{HWND, LPARAM, WPARAM},
                                UI::WindowsAndMessaging::{
                                    PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
                                },
                            };
                            let RawWindowHandle::Win32(raw) =
                                HasWindowHandle::window_handle(window).unwrap().as_raw()
                            else {
                                unreachable!()
                            };
                            let hwnd = HWND(raw.hwnd.get() as *mut _);
                            let pixels = |x: gpui::Pixels| {
                                (f32::from(x) * window.scale_factor()).round() as isize
                            };
                            let coords = LPARAM(pixels(position.x) | (pixels(position.y) << 16));
                            // SAFETY: These mouse messages pass packed coordinates by value to the test window.
                            unsafe {
                                if input_stage == 12 {
                                    PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(1), coords)
                                        .unwrap();
                                } else {
                                    if input_stage != 13 {
                                        PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(1), coords)
                                            .unwrap();
                                    }
                                    if input_stage != 11 {
                                        PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), coords)
                                            .unwrap();
                                    }
                                }
                            }
                        }
                        let keys: &[&str] = match input_stage {
                            0 => &["ctrl-f"],
                            1 => &["a", "b", "c", "left", "shift-left", "x"],
                            2 => &["ctrl-z", "ctrl-y", "ctrl-a"],
                            3 | 5 | 8 | 9 | 11..=14 => &[],
                            4 => &["z"],
                            6 => &["ctrl-f"],
                            _ => &["escape"],
                        };
                        for key in keys {
                            window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                        }
                    })
                    .unwrap();
                this.update(cx, |e, _| match input_stage {
                    0 => assert!(e.input.is_some()),
                    1..=3 => assert_eq!(e.selection.weapon_filter, "axc"),
                    4..=6 => assert_eq!(e.selection.weapon_filter, "azxc"),
                    11..=13 => assert!(e.selection.weapon_filter.is_empty()),
                    _ => assert!(e.selection.weapon_filter.is_empty() && e.input.is_none()),
                })
                .unwrap();
                // PostMessage queues a click. Wait for GPUI's next layout, which may
                // take more than one timer tick during concurrent GPU tests.
                if input_stage == 8 {
                    pane_click = Some(std::time::Instant::now());
                }
                if input_stage == 9 {
                    let ready = this.update(cx, |e, _| e.panes.width[1] > 0.).unwrap();
                    if !ready {
                        if pane_click.unwrap().elapsed() > Duration::from_secs(5) {
                            eprintln!(
                                "Inspector did not open after the minimum-width toggle click"
                            );
                            std::process::exit(1);
                        }
                        continue;
                    }
                    this.update(cx, |e, cx| {
                        e.panes = Default::default();
                        e.dialogs.menu = Some(Menu::Preview);
                        cx.notify();
                    })
                    .unwrap();
                }
                input_stage += 1;
                continue;
            }
            if stage == 30 && (15..=17).contains(&input_stage) {
                let keys: &[&str] = match input_stage {
                    15 => &["ctrl-a", "x", "tab"],
                    16 => &["ctrl-a", "2", "2", "tab"],
                    _ => &["shift-tab"],
                };
                handle
                    .update(cx, |_, window, cx| {
                        for key in keys {
                            window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                        }
                    })
                    .unwrap();
                this.update(cx, |e, _| {
                    let s = e.input.as_ref().expect("Tab should keep a field focused");
                    if input_stage == 15 {
                        assert!(s.error.is_some() && e.error_notice.is_some());
                    } else {
                        assert!(s.error.is_none() && e.error_notice.is_none());
                    }
                    let n = e
                        .entry()
                        .unwrap()
                        .children
                        .iter()
                        .position(|n| n.tag == "Damage")
                        .unwrap();
                    assert_eq!(
                        s.target == super::workbench::input::Target::Stat(n, 0, false),
                        input_stage != 16
                    );
                })
                .unwrap();
                input_stage += 1;
                continue;
            }
            if stage == 30 && input_stage == 18 {
                handle
                    .update(cx, |_, window, cx| {
                        for key in ["ctrl-a", "2", "2", "ctrl-s"] {
                            window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                        }
                    })
                    .unwrap();
                input_stage += 1;
                continue;
            }
            this.update(cx, |e, cx| {
                if e.busy || e.viewer().is_some_and(|v| v.pending) {
                    return;
                }
                fs::write(root.join("stage"), stage.to_string()).unwrap();
                if stage == 21
                    && let Some(panel) = panels.next()
                {
                    let model = e.viewer().expect("Model panel should be ready");
                    if panel == Some(Appearance) {
                        assert!(model.panel.is_none());
                    }
                    model.panel = panel;
                    model.detail = (panel == Some(Meshes)).then_some(0);
                    cx.notify();
                    return;
                }
                if stage == 24
                    && let Some(super::visual::Visual::Compare(v)) = &mut e.visual
                {
                    if v.pending {
                        return;
                    }
                    assert!(v.error.is_none());
                    if v.halves == 1 {
                        v.drag = Some(gpui::Bounds {
                            origin: gpui::point(gpui::px(0.), gpui::px(0.)),
                            size: gpui::size(gpui::px(116.), gpui::px(32.)),
                        });
                        e.slide_resize(gpui::px(58.), cx);
                        e.slide_resize(gpui::px(108.), cx);
                        cx.notify();
                        return;
                    }
                    assert_eq!(v.plan.info.size_at(v.halves), (1, 1));
                    e.apply_resize().unwrap();
                    e.start_job(cx);
                    cx.notify();
                    return;
                }
                if stage == 22 && !screenshot_started {
                    screenshot_started = true;
                    e.screenshot().unwrap();
                    e.start_job(cx);
                    cx.notify();
                    return;
                }
                if let Err(err) = step(e, &root, stage) {
                    eprintln!("Stage {stage}: {err:#} ({})", e.status);
                    std::process::exit(1);
                }
                if stage == 21 {
                    for i in 0..60 {
                        e.viewer().unwrap().options.yaw = i as f32 * 0.01;
                        e.redraw(cx);
                    }
                }
                stage += 1;
                e.start_job(cx);
                cx.notify();
            })
            .unwrap();
        }
    })
    .detach();
}

fn step(e: &mut Editor, root: &Path, i: usize) -> Result<()> {
    let count = e
        .project
        .as_ref()
        .context("Session did not reopen")?
        .1
        .weapons
        .len();
    match i {
        0 => {
            ensure!(count == 1);
            let saved = WeaponPackProject::load(&root.join("project"))?;
            ensure!(
                saved.weapons[0]
                    .info
                    .child("Damage")
                    .and_then(|n| n.attr("value"))
                    == Some("100"),
                "Saved slider value differs from the displayed value"
            );
            e.dialogs.menu = Some(Menu::Edit);
        }
        1 => {
            e.dialogs.menu = None;
            e.duplicate_selected_weapon()?;
        }
        2 => {
            ensure!(count == 2 && e.history.available(false));
            e.navigate_sidebar("enter");
            let first = e.selection.selected;
            e.navigate_sidebar("down");
            ensure!(e.selection.selected != first);
            e.navigate_sidebar("up");
            ensure!(e.selection.selected == first);
            e.undo(false)?;
        }
        3 => {
            ensure!(count == 1 && e.history.available(true));
            e.undo(true)?;
        }
        4 => {
            ensure!(count == 2);
            e.preferences.autosave_seconds = 30;
            e.duplicate_selected_weapon()?;
        }
        5 => {
            ensure!(count == 3 && history::recover(&root.join("project")).is_some());
            ensure!(e.before_switch().is_err());
        }
        6 => {
            ensure!(!e.save_pending);
            e.preferences.autosave_seconds = 0;
            e.compare()?;
        }
        7 => {
            ensure!(matches!(e.dialogs.drawer, Some(Drawer::Changes(_))));
            e.dialogs.drawer = Some(Drawer::Validation);
        }
        8 => {
            e.dialogs.drawer = None;
            e.selection.weapon_filter = "Damage".into();
            e.dialogs.menu = Some(Menu::Export);
        }
        9 => e.build(false)?,
        10 => e.build(true)?,
        11 => {
            e.dialogs.menu = None;
            e.add_assets()?;
        }
        12 => e.restore_backup()?,
        13 => e.queue_export(root.join("managed"), false)?,
        14 => {
            ensure!(root.join("managed/fxmanifest.lua").exists());
            e.dialogs.menu = Some(Menu::Export);
        }
        15 => {
            e.export_options.spawn_names = true;
            e.run_export(root.join("managed"), false, true)?;
        }
        16 => {
            ensure!(root.join("managed/spawn-names.txt").exists());
            e.queue_export(root.join("sample.zip"), true)?;
        }
        17 => {
            ensure!(root.join("sample.zip").exists());
            e.dialogs.menu = Some(Menu::Export);
            e.queue_export(root.join("cancelled.zip"), true)?;
            e.progress.as_ref().unwrap().cancel();
        }
        18 => {
            ensure!(!root.join("cancelled.zip").exists() && e.status.contains("cancelled"));
            e.dialogs.menu = None;
            e.dialogs.settings_open = true;
        }
        19 => {
            e.dialogs.settings_open = false;
            e.start_weapon_draft()?;
            e.weapon_draft.as_mut().unwrap().id = "QA_DRAFT".into();
            let model = root.join("project/assets/sample.ydr");
            let dictionary = root.join("project/assets/sample.ytd");
            ensure!(
                e.add_draft_files(vec![model.clone(), root.join("unsupported.meta")])
                    .is_err()
            );
            ensure!(e.weapon_draft.as_ref().unwrap().files.is_empty());
            e.add_draft_files(vec![model, dictionary.clone(), dictionary])?;
            e.start_weapon_draft()?;
            let draft = e.weapon_draft.as_ref().unwrap();
            ensure!(draft.id == "QA_DRAFT" && draft.files.len() == 2);
        }
        20 => {
            e.weapon_draft = None;
            e.preview_asset("sample.ydr".into(), None)?;
        }
        21 => {
            ensure!(e.visual.is_some());
            let model = e.viewer().context("Model not visible")?;
            model.options.pitch = 0.1;
            model.options.zoom = 1.3;
            model.expanded = true;
        }
        22 => {
            ensure!(e.displayed_images.len() == 1);
            let model = e.viewer().context("Preview disappeared")?;
            ensure!(
                model.expanded
                    && !model.pending
                    && !model.dirty
                    && (model.options.yaw - 0.59).abs() < 0.001
            );
            let expected = root.join("preview.png");
            let size = image::image_dimensions(&expected)
                .with_context(|| format!("Reading {}", expected.display()))?;
            ensure!(
                size == if model.report.device.starts_with("CPU") {
                    (384, 384)
                } else {
                    (3840, 2160)
                }
            );
            e.dialogs.menu = Some(Menu::File);
            e.dismiss_layer();
            ensure!(e.dialogs.menu.is_none() && e.viewer().is_some_and(|v| v.expanded));
            e.dismiss_layer();
            ensure!(e.viewer().is_some_and(|v| !v.expanded));
            ensure!(e.model_visible());
            e.dialogs.drawer = Some(Drawer::Validation);
            ensure!(!e.model_visible());
            e.dismiss_layer();
            ensure!(e.dialogs.drawer.is_none() && e.viewer().is_some());
            let original = e.selection.selected;
            e.select_entry(false, usize::from(original == 0));
            ensure!(e.visual.is_none());
            e.select_entry(false, original);
            e.queue_textures("sample.ytd".into(), None)?;
        }
        23 => {
            ensure!(e.textures.texture_entries.len() == 1);
            e.textures.texture_reduction = "50".into();
            e.preview_asset("sample.ytd".into(), Some(0))?;
        }
        24 => {
            ensure!(
                (
                    e.textures.texture_entries[0].width,
                    e.textures.texture_entries[0].height
                ) == (1, 1)
            );
            e.dismiss_layer();
            ensure!(e.textures.texture_asset.is_none() && e.textures.texture_entries.is_empty());
            e.preferences.autosave_seconds = 0;
            let backup = root.join("project/.backups/project-1.json");
            ensure!(backup.exists());
            let p = WeaponPackProject::load_manifest(&backup)?;
            e.job = Some(Box::new(move || {
                Ok(super::JobResult::Restore(super::ProjectSnapshot(
                    std::sync::Arc::new(p),
                )))
            }));
        }
        25 => {
            ensure!(count == 2);
            ensure!(e.preferences.profiles.len() == 2);
            e.dialogs.menu = Some(Menu::Edit);
        }
        26 => {
            e.dialogs.menu = None;
            let project = e.project.as_mut().unwrap();
            project.0 = root.join("invalid");
            fs::write(&project.0, b"not a directory")?;
            e.save_pending = true;
            e.queue_open(root.join("project"));
        }
        27 => {
            ensure!(
                e.save_pending
                    && e.job.is_none()
                    && e.status.contains("Save failed")
                    && e.error_notice.as_ref() == Some(&e.status)
            );
            e.project.as_mut().unwrap().0 = root.join("project");
            e.save()?;
        }
        28 => {
            ensure!(!e.save_pending && history::recovery().is_some() && e.error_notice.is_none());
        }
        29 => {
            e.navigate_issue("Missing asset sample.ydr")?;
            ensure!(e.input.is_some() && e.selection.selected == 0);
            e.commit_input()?;
            e.selection
                .selected_entries
                .extend([(false, 0), (false, 1)]);
            let n = e
                .entry()
                .unwrap()
                .children
                .iter()
                .position(|n| n.tag == "Damage")
                .unwrap();
            let value = e.entry().unwrap().children[n]
                .attr("value")
                .unwrap()
                .to_owned();
            e.open_sections
                .insert(super::workbench::Section::Ballistics);
            e.begin_input(super::workbench::input::Target::Stat(n, 0, false), value);
        }
        30 => {
            let project = WeaponPackProject::load(&root.join("project"))?;
            ensure!(
                project.weapons.iter().all(|entry| entry
                    .info
                    .child("Damage")
                    .unwrap()
                    .attr("value")
                    == Some("22"))
            );
            ensure!(super::diagnostics::startup_log_path().is_file());
            e.dialogs.menu = Some(Menu::Help);
        }
        stage if stage < 31 + 6 * dialog_cycles() => {
            let cycle = (stage - 31) / 6;
            ensure!(count == 2);
            e.dialogs.menu = None;
            match (stage - 31) % 6 {
                0 => {
                    e.dialogs.menu = Some(Menu::Export);
                    e.build(false)?;
                    ensure!(e.build(true).is_err());
                }
                1 => {
                    ensure!(
                        root.join(format!("published_{cycle}/fxmanifest.lua"))
                            .is_file()
                    );
                    e.dialogs.menu = Some(Menu::Export);
                    e.build(true)?;
                }
                2 => {
                    ensure!(root.join(format!("archive_{cycle}.zip")).metadata()?.len() > 0);
                    e.add_assets()?;
                }
                3 => {
                    ensure!(
                        e.project
                            .as_ref()
                            .unwrap()
                            .1
                            .assets
                            .contains("additional.ytd")
                    );
                    e.add_metadata()?;
                }
                4 => {
                    ensure!(e.status.contains("Unsupported metadata root"));
                    e.open()?;
                }
                _ => {
                    ensure!(e.status.contains("line 1"));
                    e.open()?;
                }
            }
        }
        _ => {
            ensure!(e.status.starts_with("Opened") && count == 2);
            fs::write(root.join("passed"), "ok")?;
            std::process::exit(0);
        }
    }
    Ok(())
}
