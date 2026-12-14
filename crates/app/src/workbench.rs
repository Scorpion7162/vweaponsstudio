use super::*;
use crate::icons::icon as raw_icon;
use gpui::prelude::FluentBuilder;
use std::time::SystemTime;
#[path = "builder_ui.rs"]
mod builder_ui;
pub(super) use builder_ui::StatDrag;

const CHROME: u32 = 0x10100f;
const SIDEBAR: u32 = 0x1a1917;
const CANVAS: u32 = 0x151412;
const INPUT: u32 = 0x22201e;
const HAIRLINE: u32 = 0x2b2926;
const FOCUS: u32 = 0xf97316;
const LINE: u32 = 0x393633;
const FG: u32 = 0xf6f3ed;
const MUTED: u32 = 0xb0aaa2;
const HOVER: u32 = 0x2d2a26;
const ACCENT: u32 = 0xf97316;
const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "Cascadia Mono"
};
const UI_FONT: &str = if cfg!(target_os = "macos") {
    "Helvetica Neue"
} else {
    "Segoe UI"
};
const SHORTCUT_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

thread_local! {
    static PALETTE: std::cell::Cell<(preferences::Theme, u32)> =
        const { std::cell::Cell::new((preferences::Theme::Carbon, ACCENT)) };
}

fn theme_color(base: u32) -> u32 {
    PALETTE.with(|cell| {
        let (theme, accent) = cell.get();
        if base == ACCENT {
            return accent;
        }
        match theme {
            preferences::Theme::Carbon => base,
            preferences::Theme::Black => match base {
                CHROME => 0x090909,
                SIDEBAR => 0x101010,
                CANVAS => 0x141414,
                HOVER => 0x1c1c1c,
                INPUT => 0x202020,
                LINE => 0x343434,
                HAIRLINE => 0x242424,
                _ => base,
            },
            preferences::Theme::Light => match base {
                CHROME => 0xf1efeb,
                SIDEBAR => 0xffffff,
                CANVAS => 0xf7f6f3,
                HOVER => 0xffffff,
                INPUT => 0xfefefe,
                LINE => 0xcfcfd5,
                HAIRLINE => 0xeae8e3,
                FG => 0x18181b,
                MUTED => 0x52525b,
                _ => base,
            },
        }
    })
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum WeaponBranch {
    Class(bool, Archetype),
    Folder(usize),
    ComponentClass(Archetype),
    ComponentWeapon(usize),
    UnlinkedComponents,
}

#[derive(Clone)]
struct WeaponDrag {
    index: usize,
    name: String,
}

impl Render for WeaponDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .shadow_md()
            .bg(rgb(theme_color(INPUT)))
            .text_color(rgb(theme_color(FG)))
            .child(self.name.clone())
    }
}

enum SidebarRow {
    Header(&'static str),
    WeaponGroup(bool, &'static str),
    Branch(WeaponBranch, String, f32),
    Entry(usize, bool, String, f32),
    File(String),
    Asset(String),
}
#[derive(PartialEq, Eq)]
struct SidebarKey {
    query: String,
    advanced: bool,
    collapsed: [bool; 2],
    branches: std::collections::BTreeSet<WeaponBranch>,
}

type Property = (Vec<usize>, Option<usize>, String, String);
type Properties = std::sync::Arc<Vec<Property>>;

#[derive(Default)]
struct InspectorCache {
    selection: Option<(usize, bool, bool)>,
    sections: [Option<Properties>; 8],
}

#[derive(Default)]
pub(super) struct RenderCache {
    sidebar: std::cell::RefCell<Option<(SidebarKey, std::sync::Arc<Vec<SidebarRow>>)>>,
    inspector: std::cell::RefCell<InspectorCache>,
}

impl RenderCache {
    pub(super) fn clear(&mut self) {
        self.sidebar.get_mut().take();
        self.clear_inspector();
    }

    pub(super) fn clear_inspector(&mut self) {
        *self.inspector.get_mut() = InspectorCache::default();
    }
}

pub(super) enum OrganiseMenu {
    Class,
    Move,
    NewFolder {
        patch: bool,
        class: Option<Archetype>,
        name: String,
        replace: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    File,
    Edit,
    Help,
    Import,
    Resources,
    YtdConfirmation,
    Preview,
    Export,
    ExportFinished,
    ExportGuide,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Drawer {
    SelectedXml,
    File(String),
    Validation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    General,
    Ballistics,
    Ammo,
    Recoil,
    Effects,
    Aim,
    Attachments,
    All,
}

impl Section {
    fn of(tag: &str) -> Self {
        if tag.starts_with("FirstPerson")
            || tag.starts_with("Reticule")
            || tag.contains("AimOffset")
        {
            Self::Aim
        } else if tag.contains("Attach") || tag.contains("Component") {
            Self::Attachments
        } else if tag.contains("Recoil") || tag.contains("Spread") || tag.contains("Accuracy") {
            Self::Recoil
        } else if tag.contains("Audio")
            || tag.contains("Effect")
            || tag.contains("Fx")
            || tag.contains("Flash")
        {
            Self::Effects
        } else if [
            "Damage", "Range", "Ammo", "Bullet", "Clip", "Fire", "Reload", "HeadShot",
        ]
        .iter()
        .any(|part| tag.contains(part))
        {
            Self::Ballistics
        } else {
            Self::General
        }
    }
}

type Command = fn(&mut Editor) -> Result<()>;

fn control(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    bare_control(id, label).hover(|style| style.bg(rgb(theme_color(HOVER))))
}

fn action_icon(label: &str) -> Option<&'static str> {
    match label {
        "Save" | "● Save" | "Save project" => Some("save"),
        "↗ Asset folder" | "Open project…" | "FiveM resource folder" => Some("folder"),
        "New project" | "＋ Metadata" | "＋ Assets" | "Add Weapon" => Some("add"),
        "◇ CodeWalker" | "Open in CodeWalker" => Some("mesh"),
        "View Generated XML" | "Selected XML" | "fxmanifest.lua" => Some("code"),
        "Export Resource" => Some("build"),
        _ => None,
    }
}
fn icon(name: &'static str) -> Svg {
    raw_icon(name).text_color(rgb(theme_color(MUTED)))
}

fn surface() -> Div {
    div().rounded_lg().bg(rgb(theme_color(SIDEBAR)))
}

fn page_title(label: &'static str) -> Div {
    div()
        .text_size(px(28.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

fn checkbox_row(
    id: &'static str,
    label: &'static str,
    description: Option<&'static str>,
    checked: bool,
) -> Stateful<Div> {
    control(id, "")
        .h_auto()
        .min_h(px(44.))
        .w_full()
        .flex_shrink_0()
        .px_3()
        .py_2()
        .gap_3()
        .items_center()
        .child(
            div()
                .size(px(18.))
                .flex_shrink_0()
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(theme_color(MUTED)))
                .bg(rgb(theme_color(INPUT)))
                .flex()
                .items_center()
                .justify_center()
                .when(checked, |mark| {
                    mark.bg(rgb(theme_color(FG)))
                        .border_color(rgb(theme_color(FG)))
                        .child(
                            icon("check")
                                .size(px(13.))
                                .text_color(rgb(theme_color(CANVAS))),
                        )
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .whitespace_normal()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                .when_some(description, |row, text| {
                    row.child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(theme_color(MUTED)))
                            .child(text),
                    )
                }),
        )
}

fn bare_control(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .px_2()
        .rounded_md()
        .flex()
        .items_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .cursor_pointer()
        .child(label.into())
}

fn value_field(
    index: usize,
    text: String,
    width: f32,
    editing: bool,
    replace: bool,
    unit: Option<&'static str>,
) -> Stateful<Div> {
    let keep_caret_visible = editing && !replace && text.chars().count() as f32 * 9. + 24. > width;
    let value = div()
        .flex()
        .items_center()
        .when(editing, |value| value.flex_shrink_0())
        .when(!editing, |value| value.min_w_0())
        .whitespace_nowrap()
        .child(
            div()
                .when(editing, |value| value.flex_shrink_0())
                .when(editing && replace, |selection| {
                    selection.bg(rgb(0x75451f)).text_color(rgb(theme_color(FG)))
                })
                .when(!editing, |value| value.truncate())
                .child(text),
        )
        .when(editing && !replace, |value| {
            value.child(
                div()
                    .ml(px(1.))
                    .w(px(1.))
                    .h(px(17.))
                    .bg(rgb(theme_color(ACCENT))),
            )
        });

    div()
        .id(("value", index))
        .rounded_md()
        .h(px(36.))
        .px_2()
        .flex()
        .items_center()
        .w(px(width))
        .when(keep_caret_visible, |field| field.justify_end())
        .when(!editing, |field| field.cursor_pointer())
        .when(editing, |field| field.cursor_text())
        .hover(|style| {
            style
                .bg(rgb(theme_color(HOVER)))
                .border_color(rgb(theme_color(FOCUS)))
        })
        .when(unit.is_some(), |field| field.justify_between().gap_2())
        .child(value)
        .when_some(unit, |field, unit| {
            field.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child(unit),
            )
        })
}
fn primary(button: Stateful<Div>) -> Stateful<Div> {
    button
        .h(px(36.))
        .px_3()
        .bg(rgb(theme_color(FG)))
        .text_color(rgb(theme_color(CANVAS)))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.bg(rgba((theme_color(FG) << 8) | 0xe8)))
}

fn heading(label: &'static str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(theme_color(MUTED)))
        .child(label)
}

fn divider() -> Div {
    div().w(px(1.)).h(px(18.)).mx_1().bg(rgb(theme_color(LINE)))
}

fn titlebar_drag_area(area: Div, window: &Window) -> Div {
    if !cfg!(windows) || window.is_fullscreen() {
        return area;
    }
    area.on_mouse_down(MouseButton::Left, |_, _window, cx| {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use windows::Win32::{
                Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
                UI::{
                    Input::KeyboardAndMouse::{DragDetect, ReleaseCapture},
                    WindowsAndMessaging::{
                        GetCursorPos, GetWindowRect, HTCAPTION, IsZoomed, PostMessageW, SC_MOVE,
                        SW_RESTORE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
                        ShowWindow, WM_SYSCOMMAND,
                    },
                },
            };

            let mut start = POINT::default();
            if unsafe { GetCursorPos(&mut start) }.is_err() {
                return;
            }
            // Wait until GPUI's mouse callback returns before entering a native move loop.
            _window.defer(cx, move |window, _| {
                let Ok(handle) = HasWindowHandle::window_handle(window) else {
                    return;
                };
                let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                    return;
                };
                let hwnd = HWND(handle.hwnd.get() as *mut _);
                unsafe {
                    let _ = ReleaseCapture();
                    if IsZoomed(hwnd).as_bool() {
                        let mut maximized = RECT::default();
                        if GetWindowRect(hwnd, &mut maximized).is_err()
                            || !DragDetect(hwnd, start).as_bool()
                        {
                            return;
                        }
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let mut restored = RECT::default();
                        let mut cursor = POINT::default();
                        if GetWindowRect(hwnd, &mut restored).is_ok()
                            && GetCursorPos(&mut cursor).is_ok()
                        {
                            let fraction = (f64::from(start.x - maximized.left)
                                / f64::from((maximized.right - maximized.left).max(1)))
                            .clamp(0., 1.);
                            let anchor =
                                (fraction * f64::from(restored.right - restored.left)) as i32;
                            let caption_offset = (start.y - maximized.top).max(0);
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                cursor.x - anchor,
                                cursor.y - caption_offset,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                    }
                    let _ = ReleaseCapture();
                    let _ = PostMessageW(
                        Some(hwnd),
                        WM_SYSCOMMAND,
                        WPARAM((SC_MOVE | HTCAPTION) as usize),
                        LPARAM(0),
                    );
                }
            });
            cx.stop_propagation();
        }
        #[cfg(not(windows))]
        let _ = cx;
    })
}

impl Editor {
    fn action(label: &'static str, command: Command, cx: &mut Context<Self>) -> Stateful<Div> {
        bare_control(label, "")
            .gap_2()
            .when(label != "Add Weapon", |button| {
                button.hover(|style| style.bg(rgb(theme_color(HOVER))))
            })
            .when_some(action_icon(label), |button, glyph| {
                button.child(if label == "Add Weapon" {
                    icon(glyph).text_color(rgb(theme_color(CANVAS)))
                } else {
                    icon(glyph)
                })
            })
            .child(match label {
                "↗ Asset folder" => "Asset folder",
                "◇ CodeWalker" => "CodeWalker",
                "＋ Metadata" => "Metadata",
                "＋ Assets" => "Assets",
                _ => label,
            })
            .when(label == "Add Weapon", primary)
            .when(matches!(label, "Save" | "● Save"), |button| {
                button.h(px(36.)).px_3().bg(rgb(theme_color(INPUT)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                let result = if this.busy
                    && !matches!(
                        label,
                        "Save" | "● Save" | "Save project" | "Selected XML" | "fxmanifest.lua"
                    ) {
                    Err(anyhow::anyhow!("Wait for the current project operation"))
                } else {
                    command(this)
                };
                this.report(result, cx);
            }))
    }

    fn menu_button(
        menu: Menu,
        label: &'static str,
        accent: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let glyph = match menu {
            Menu::File | Menu::Import | Menu::Resources => "folder",
            Menu::Edit => "edit",
            Menu::Preview => "code",
            Menu::Export | Menu::ExportFinished | Menu::ExportGuide => "build",
            Menu::Help => "help",
            Menu::YtdConfirmation => "refresh",
        };
        let item = bare_control(label, "")
            .gap_2()
            .child(icon(glyph).when(accent, |icon| icon.text_color(rgb(theme_color(CANVAS)))))
            .child(label);
        (if accent {
            primary(item)
        } else {
            item.hover(|style| style.bg(rgb(theme_color(HOVER))))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.menu = if this.menu == Some(menu) {
                None
            } else {
                Some(menu)
            };
            cx.notify();
        }))
    }

    fn show(&mut self, drawer: Drawer) {
        self.drawer = if self.drawer.as_ref() == Some(&drawer) {
            None
        } else {
            Some(drawer)
        };
    }

    fn menu_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        Some(match self.menu? {
            Menu::YtdConfirmation => self.ytd_confirmation(cx),
            Menu::File => div()
                .child(Self::action("New project", Self::create, cx))
                .child(Self::action("Open project…", Self::open, cx))
                .child(Self::action(
                    "Import resource…",
                    |this| this.import(false),
                    cx,
                ))
                .child(Self::action(
                    "Import replacement…",
                    |this| this.import(true),
                    cx,
                ))
                .child(Self::action(
                    "Save project",
                    |this| {
                        if this.edit.is_some() {
                            this.apply()
                        } else {
                            this.save()
                        }
                    },
                    cx,
                ))
                .child(control("more-edit", "Edit").on_click(cx.listener(|this, _, _, cx| {
                    this.menu = Some(Menu::Edit);
                    cx.notify();
                })))
                .child(control("more-help", "Help").on_click(cx.listener(|this, _, _, cx| {
                    this.menu = Some(Menu::Help);
                    cx.notify();
                }))),
            Menu::Edit => div()
                .child(
                    control("focus-filter", format!("Filter weapons   {SHORTCUT_KEY}+F")).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.menu = None;
                            window.focus(&this.filter_focus, cx);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    control("copy-id", "Copy selected IDs").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu = None;
                            this.copy_entry_values(false, cx);
                        },
                    )),
                ),
            Menu::Help => div()
                .p_2()
                .text_size(px(12.))
                .child(
                    div()
                        .pb_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(concat!("vWeapons Studio ", env!("CARGO_PKG_VERSION"))),
                )
                .child(div().pb_2().text_color(rgb(theme_color(MUTED))).child(
                    "Create a weapon pack, click Add Weapon, and pick a class and base. Enter a game ID, add your model, then export the resource."
                ))
                .child(format!("{SHORTCUT_KEY}+S   Save project"))
                .child(div().child(format!("{SHORTCUT_KEY}+E   Export menu")))
                .child(div().child(format!("{SHORTCUT_KEY}+F   Filter resources")))
                .child(div().child("F11   Fullscreen"))
                .child(div().child(format!("{SHORTCUT_KEY}+click   Select multiple entries"))),
            Menu::Resources => div().child(heading("RESOURCES FOUND")).child(
                div()
                    .id("found-resources")
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .children(self.resource_candidates.iter().enumerate().map(
                        |(index, folder)| {
                            let folder = folder.clone();
                            control(("resource-candidate", index), display_path(&folder))
                                .text_size(px(11.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.menu = None;
                                    let result = this.import_path(folder.clone(), false);
                                    this.report(result, cx);
                                }))
                        },
                    )),
            ),
            Menu::Import => div()
                .child(Self::action(
                    "FiveM resource folder",
                    |this| this.import(false),
                    cx,
                ))
                .child(Self::action(
                    "Loose replacement .meta",
                    |this| this.import(true),
                    cx,
                )),
            Menu::Preview => div()
                .child(Self::action("Validate project", |this| {
                    this.refresh_diagnostics();
                    this.show(Drawer::Validation);
                    Ok(())
                }, cx))
                .child(control("open-ytd-tools", "Optimise all YTDs").on_click(cx.listener(|this, _, _, cx| {
                    this.menu = Some(Menu::YtdConfirmation);
                    cx.notify();
                })))

                .child(Self::action(
                    "View Generated XML",
                    |this| {
                        this.advanced = true;
                        this.show(Drawer::SelectedXml);
                        Ok(())
                    },
                    cx,
                ))
                .child(Self::action(
                    "fxmanifest.lua",
                    |this| {
                        this.show(Drawer::File("fxmanifest.lua".into()));
                        Ok(())
                    },
                    cx,
                )),
            Menu::Export => div()
                .flex().flex_col().gap_4()
                .child(page_title("Export resource"))
                .child(div().text_color(rgb(theme_color(MUTED))).child(
                    "Every export includes an install guide with the resource name and weapon IDs."
                ))
                .child(surface().flex().flex_col().gap_1().p_3()
                    .child(div().px_3().py_1().child(heading("Include with the pack")))
                    .child(checkbox_row("inventory-output", "Include ox_inventory setup",
                        Some("Adds weapon entries and tells the installer where to paste them."),
                        self.export_options.ox_inventory,
                    ).on_click(cx.listener(|this, _, _, cx| {
                        this.export_options.ox_inventory = !this.export_options.ox_inventory;
                        cx.notify();
                    })))
                    .child(checkbox_row("spawn-output", "Include a weapon ID list", None,
                        self.export_options.spawn_names,
                    ).on_click(cx.listener(|this, _, _, cx| {
                        this.export_options.spawn_names = !this.export_options.spawn_names;
                        cx.notify();
                    }))))
                .when(self.export_options.ox_inventory, |panel| panel.child(self.inventory_export_fields(cx)))
                .child(div().flex().flex_wrap().gap_2().children(
                    [
                        ("Export folder", (|this: &mut Editor| this.build(false)) as Command),
                        ("Export ZIP", (|this: &mut Editor| this.build(true)) as Command),
                        ("Export to FXServer", Self::export_to_fxserver as Command),
                    ].into_iter().map(|(label, export)| {
                        let button = bare_control(label, label).h(px(36.)).px_3();
                        (if label == "Export folder" { primary(button) } else { button.bg(rgb(theme_color(INPUT))).hover(|style| style.bg(rgb(theme_color(HOVER)))) })
                            .when(self.busy, |button| button.opacity(0.5))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.busy {
                                    let result = export(this);
                                    this.report(result, cx);
                                }
                            }))
                    }),
                ))
                .when(self.finished_export.is_some(), |panel| panel.child(
                    control("last-export", "View last export").on_click(cx.listener(|this, _, _, cx| {
                        this.menu = Some(Menu::ExportFinished);
                        cx.notify();
                    }))
                ))
                .when(self.busy, |panel| panel.child(self.status.clone())),
            Menu::ExportFinished | Menu::ExportGuide => self.export_result_panel(cx)?,

        })
    }

    fn inventory_export_fields(&self, cx: &mut Context<Self>) -> Div {
        let panel = div()
            .p_4()
            .rounded_lg()
            .bg(rgb(theme_color(SIDEBAR)))
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("OX_INVENTORY ITEMS"))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child("Click a label or weight to edit it. Weight is in grams."),
            );
        let Some((_, project)) = &self.project else {
            return panel;
        };
        panel.children(
            project
                .weapons
                .iter()
                .filter(|weapon| !weapon.patch)
                .enumerate()
                .map(|(index, weapon)| {
                    let id = weapon.info.field("Name");
                    let item = self
                        .export_options
                        .inventory_items
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| weapon.inventory_item());
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_color(rgb(theme_color(MUTED)))
                                .font_family(MONO)
                                .child(id.to_owned())
                                .when_some(weapon.inventory_ammo(), |label, ammo| {
                                    label.child(format!("  -  {ammo}"))
                                }),
                        )
                        .child(div().flex().gap_2().children(
                            [(false, item.label), (true, item.weight.to_string())].map(
                                |(weight, original)| {
                                    let active = self
                                        .inventory_edit
                                        .as_ref()
                                        .filter(|(key, field, _, _)| key == id && *field == weight);
                                    let text = active.map_or_else(
                                        || original.clone(),
                                        |(_, _, value, _)| format!("{value}|"),
                                    );
                                    let id = id.to_owned();
                                    control(
                                        (
                                            if weight {
                                                "inventory-weight"
                                            } else {
                                                "inventory-label"
                                            },
                                            index,
                                        ),
                                        if weight { format!("{text} g") } else { text },
                                    )
                                    .h(px(34.))
                                    .bg(rgb(theme_color(INPUT)))
                                    .cursor_text()
                                    .when(!weight, |field| {
                                        field.flex_1().min_w_0().overflow_hidden()
                                    })
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            if let Err(error) = this.commit_inventory_edit() {
                                                this.report(Err(error), cx);
                                                return;
                                            }
                                            this.inventory_edit =
                                                Some((id.clone(), weight, original.clone(), true));
                                            window.focus(&this.focus, cx);
                                            cx.notify();
                                        },
                                    ))
                                },
                            ),
                        ))
                }),
        )
    }

    fn export_dialog(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("export-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000085))
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .child(
                div()
                    .w_full()
                    .max_w(px(680.))
                    .max_h((window.viewport_size().height - px(32.)).max(px(120.)))
                    .flex()
                    .flex_col()
                    .rounded_lg()
                    .bg(rgb(theme_color(CANVAS)))
                    .child(
                        div().flex().justify_end().px_4().pt_3().child(
                            control("close-export-dialog", "")
                                .size(px(30.))
                                .px_0()
                                .justify_center()
                                .child(icon("close").text_color(rgb(theme_color(FG))))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.menu = None;
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(
                        div()
                            .id("export-dialog-scroll")
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_6()
                            .pb_6()
                            .children(self.menu_panel(cx)),
                    ),
            )
    }

    fn export_result_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (path, guide) = self.finished_export.as_ref()?;
        let guide_open = self.menu == Some(Menu::ExportGuide);
        let folder = if path.is_dir() {
            path.clone()
        } else {
            path.parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."))
                .to_owned()
        };
        let panel = div()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if guide_open {
                        "Install guide"
                    } else {
                        "Export complete"
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child(display_path(path)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        control("open-export-folder", "Open folder").on_click(cx.listener(
                            move |this, _, _, cx| {
                                let result = Self::open_folder(&folder);
                                this.report(result, cx);
                            },
                        )),
                    )
                    .child(
                        control(
                            "view-export-guide",
                            if guide_open {
                                "Back"
                            } else {
                                "View install guide"
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = Some(if guide_open {
                                Menu::ExportFinished
                            } else {
                                Menu::ExportGuide
                            });
                            cx.notify();
                        })),
                    )
                    .when(guide.inventory_entries.is_some(), |row| {
                        row.child(
                            control("copy-export-inventory", "Copy ox_inventory entries").on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(entries) = this
                                        .finished_export
                                        .as_ref()
                                        .and_then(|(_, guide)| guide.inventory_entries.as_ref())
                                    {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            entries.clone(),
                                        ));
                                        this.status = "Copied ox_inventory entries".into();
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                    }),
            );
        Some(panel.when(guide_open, |panel| {
            panel.child(
                div()
                    .id("export-install-guide")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .bg(rgb(theme_color(INPUT)))
                    .rounded_md()
                    .p_2()
                    .children(
                        guide
                            .instructions
                            .lines()
                            .filter(|line| !line.starts_with("```"))
                            .map(|line| {
                                div()
                                    .min_h(px(10.))
                                    .child(line.trim_start_matches('#').trim_start().to_owned())
                            }),
                    ),
            )
        }))
    }

    fn has_dirty_fields(&self) -> bool {
        !self.dirty_entries.is_empty()
            || (self.edit.is_some() && !self.replace_on_type && !self.choices_open)
    }
    fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut bar = div()
            .h(px(44.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .bg(rgb(theme_color(CHROME)))
            .when(self.project.is_some(), |chrome| {
                chrome.border_b_1().border_color(rgb(theme_color(LINE)))
            })
            .when(cfg!(windows), |bar| {
                bar.child(titlebar_drag_area(
                    div()
                        .px_2()
                        .h_full()
                        .flex()
                        .items_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("vWeapons Studio"),
                    window,
                ))
            });
        if self.project.is_some() {
            bar = bar
                .child(Self::menu_button(Menu::File, "File", false, cx))
                .child(Self::menu_button(Menu::Preview, "View", false, cx));
        }
        bar = bar.child(titlebar_drag_area(
            div().flex_1().min_w(px(24.)).h_full(),
            window,
        ));
        if self.project.is_some() {
            let mut modes = div()
                .flex()
                .items_center()
                .border_1()
                .border_color(rgb(theme_color(LINE)));
            for (advanced, label) in [(false, "Simple"), (true, "Advanced")] {
                modes = modes.child(
                    control(label, label)
                        .h(px(33.))
                        .px_3()
                        .when(self.advanced == advanced, |item| {
                            item.bg(rgb(theme_color(HOVER)))
                                .text_color(rgb(theme_color(ACCENT)))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.advanced = advanced;
                            this.menu = None;
                            if !advanced {
                                this.drawer = None;
                            }
                            cx.notify();
                        })),
                );
            }
            bar = bar.child(modes).child(divider());
        }
        if self.project.is_some() {
            bar = bar.child(Self::action(
                if self.has_dirty_fields() {
                    "● Save"
                } else {
                    "Save"
                },
                |this| {
                    if this.edit.is_some() {
                        this.apply()
                    } else {
                        this.save()
                    }
                },
                cx,
            ));
        }
        bar = bar.child(
            bare_control("settings", "")
                .gap_2()
                .child(icon("settings"))
                .child("Settings")
                .h(px(33.))
                .px_3()
                .hover(|button| button.bg(rgb(theme_color(HOVER))))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_open = !this.settings_open;
                    this.settings_edit = None;
                    this.menu = None;
                    cx.notify();
                })),
        );
        if self.project.is_some() {
            bar = bar.child(Self::menu_button(Menu::Export, "Export Resource", true, cx));
        }
        if cfg!(windows) && !window.is_fullscreen() {
            bar = bar.child(divider()).children(
                [
                    ("caption-minimise", "−", WindowControlArea::Min),
                    (
                        "caption-maximise",
                        if window.is_maximized() { "❐" } else { "□" },
                        WindowControlArea::Max,
                    ),
                    ("caption-close", "×", WindowControlArea::Close),
                ]
                .into_iter()
                .map(|(id, symbol, area)| {
                    control(id, symbol)
                        .w(px(36.))
                        .h_full()
                        .px_0()
                        .justify_center()
                        .occlude()
                        .window_control_area(area)
                }),
            );
        }
        bar
    }

    fn welcome(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut recents = surface()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(div().px_4().py_3().child(heading("Recent projects")));
        let projects = self.recents.as_deref().unwrap_or_default();
        if projects.is_empty() {
            let message = if self.recents.is_none() {
                "Loading recent projects…"
            } else {
                "Projects you open will appear here."
            };
            recents = recents.child(
                div()
                    .p_4()
                    .text_color(rgb(theme_color(MUTED)))
                    .child(message),
            );
        }
        for (index, recent) in projects.iter().enumerate() {
            let folder = recent.folder.clone();
            let name = recent.name.clone();
            let detail = recent
                .weapon_count
                .map(weapon_count)
                .unwrap_or_else(|| "Unavailable".into());
            let modified = recent.modified.map(modified_label).unwrap_or_default();
            recents = recents.child(
                div()
                    .id(("recent", index))
                    .px_4()
                    .py_3()
                    .rounded_md()
                    .mx_2()
                    .cursor_pointer()
                    .hover(|style| {
                        style
                            .bg(rgb(theme_color(HOVER)))
                            .text_color(rgb(theme_color(FG)))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .child(div().truncate().child(name))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(rgb(theme_color(ACCENT)))
                                    .child(detail),
                            ),
                    )
                    .child(
                        div()
                            .mt_1()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(theme_color(MUTED)))
                            .child(display_path(&folder)),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme_color(MUTED)))
                            .child(modified),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let result = if this.busy {
                            Err(anyhow::anyhow!("Wait for the current project operation"))
                        } else {
                            this.queue_open(folder.clone());
                            Ok(())
                        };
                        this.report(result, cx);
                    })),
            );
        }
        let mut start = surface()
            .flex_1()
            .min_w_0()
            .child(div().px_4().py_3().child(heading("Quick start")));
        for (glyph, title, detail, command) in [
            (
                "add",
                "New weapon pack",
                "Create a blank multi-weapon FiveM resource.",
                Some(Self::create as Command),
            ),
            (
                "folder",
                "Open project",
                "Load an existing project.json workspace.",
                Some(Self::open as Command),
            ),
            (
                "file",
                "Import existing resource",
                "Open an unpacked resource or loose replacement .meta.",
                None,
            ),
        ] {
            start = start.child(
                div()
                    .id(title)
                    .px_4()
                    .py_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_md()
                    .mx_2()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(theme_color(HOVER))))
                    .child(
                        div()
                            .size(px(34.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .bg(rgb(theme_color(INPUT)))
                            .child(icon(glyph)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child(detail),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(command) = command {
                            let result = if this.busy {
                                Err(anyhow::anyhow!("Wait for the current project operation"))
                            } else {
                                command(this)
                            };
                            this.report(result, cx);
                        } else {
                            this.menu = if this.menu == Some(Menu::Import) {
                                None
                            } else {
                                Some(Menu::Import)
                            };
                            cx.notify();
                        }
                    })),
            );
        }
        if matches!(self.menu, Some(Menu::Import | Menu::Resources)) {
            if let Some(panel) = self.menu_panel(cx) {
                start = start.child(panel.px_4().py_2().bg(rgb(theme_color(CHROME))));
            }
        }
        div().id("welcome").flex_1().min_h_0().overflow_y_scroll()
            .child(div().mx_auto().max_w(px(980.)).px_8().py_12()
                .child(page_title("Weapon packs"))
                .child(div().mt_6().flex().gap_4().child(start).child(recents))
                .child(div().mt_4().text_size(px(12.)).text_color(rgb(theme_color(MUTED))).child("Drop a project, resource folder, or replacement .meta anywhere in this window.")))
    }

    fn sidebar_rows(
        &self,
        project: &WeaponPackProject,
        files: &std::collections::BTreeMap<String, String>,
    ) -> std::sync::Arc<Vec<SidebarRow>> {
        let key = SidebarKey {
            query: self.weapon_filter.trim().to_ascii_lowercase(),
            advanced: self.advanced,
            collapsed: self.collapsed_weapons,
            branches: self.collapsed_weapon_nodes.clone(),
        };
        if let Some((cached, rows)) = self.render_cache.sidebar.borrow().as_ref() {
            if *cached == key {
                return rows.clone();
            }
        }
        let mut items = Vec::new();
        let query = key.query.as_str();
        let mut matching_weapons = 0;
        for (patch, heading) in [(false, "ADD-ON WEAPONS"), (true, "BASE OVERRIDES")] {
            let weapons: Vec<_> = project
                .weapons
                .iter()
                .enumerate()
                .filter(|(_, entry)| {
                    entry.patch == patch
                        && (query.is_empty()
                            || entry
                                .info
                                .field("Name")
                                .to_ascii_lowercase()
                                .contains(&query))
                })
                .collect();
            matching_weapons += weapons.len();
            items.push(SidebarRow::WeaponGroup(patch, heading));
            if self.collapsed_weapons[usize::from(patch)] && query.is_empty() {
                continue;
            }
            let mut by_folder = std::collections::BTreeMap::<_, Vec<_>>::new();
            let mut by_class = std::collections::BTreeMap::<_, Vec<_>>::new();
            for (index, entry) in weapons {
                let folder = entry.sidebar_folder.filter(|&id| {
                    project
                        .weapon_folders
                        .get(id)
                        .is_some_and(|folder| folder.patch == patch)
                });
                if let Some(folder) = folder {
                    by_folder.entry(folder).or_default().push((index, entry));
                } else {
                    by_class
                        .entry(sidebar_class(entry))
                        .or_default()
                        .push((index, entry));
                }
            }
            let mut folders_by_class = std::collections::BTreeMap::<_, Vec<_>>::new();
            for (id, folder) in project.weapon_folders.iter().enumerate() {
                if folder.patch == patch && (query.is_empty() || by_folder.contains_key(&id)) {
                    folders_by_class
                        .entry(folder.class)
                        .or_default()
                        .push((id, folder));
                }
            }
            for class in std::iter::once(None).chain(Archetype::ALL.into_iter().map(Some)) {
                let folders = folders_by_class.remove(&class).unwrap_or_default();
                let unfiled = class
                    .and_then(|class| by_class.remove(&class))
                    .unwrap_or_default();
                if let Some(class) = class {
                    if unfiled.is_empty() && folders.is_empty() {
                        continue;
                    }
                    let branch = WeaponBranch::Class(patch, class);
                    items.push(SidebarRow::Branch(branch, class.label().into(), 16.));
                    if query.is_empty() && self.collapsed_weapon_nodes.contains(&branch) {
                        continue;
                    }
                }
                for (id, folder) in folders {
                    let branch = WeaponBranch::Folder(id);
                    let indent = if class.is_some() { 28. } else { 16. };
                    items.push(SidebarRow::Branch(branch, folder.name.clone(), indent));
                    if query.is_empty() && self.collapsed_weapon_nodes.contains(&branch) {
                        continue;
                    }
                    items.extend(by_folder.remove(&id).into_iter().flatten().map(
                        |(index, entry)| {
                            SidebarRow::Entry(
                                index,
                                false,
                                entry.info.field("Name").into(),
                                indent + 12.,
                            )
                        },
                    ));
                }
                items.extend(unfiled.into_iter().map(|(index, entry)| {
                    SidebarRow::Entry(index, false, entry.info.field("Name").into(), 28.)
                }));
            }
        }
        if !query.is_empty() && matching_weapons == 0 {
            items.push(SidebarRow::Header("NO MATCHING WEAPONS"));
        }
        if !project.components.is_empty() {
            items.push(SidebarRow::Header("COMPONENTS"));
            let by_name: std::collections::HashMap<_, Vec<_>> = {
                let mut names = std::collections::HashMap::<_, Vec<_>>::new();
                for (index, entry) in project.components.iter().enumerate() {
                    names
                        .entry(entry.info.field("Name").to_ascii_uppercase())
                        .or_default()
                        .push(index);
                }
                names
            };
            let mut grouped = std::collections::BTreeMap::<_, Vec<_>>::new();
            let mut linked = std::collections::BTreeSet::new();
            for (index, weapon) in project.weapons.iter().enumerate() {
                let mut components = std::collections::BTreeSet::new();
                if let Some(points) = weapon.info.child("AttachPoints") {
                    for point in &points.children {
                        if let Some(entries) = point.child("Components") {
                            for entry in &entries.children {
                                let name = entry.field("Name");
                                if !name.is_empty() {
                                    if let Some(indices) = by_name.get(&name.to_ascii_uppercase()) {
                                        components.extend(indices.iter().copied());
                                    }
                                }
                            }
                        }
                    }
                }
                linked.extend(components.iter().copied());
                if !components.is_empty()
                    && (query.is_empty()
                        || weapon
                            .info
                            .field("Name")
                            .to_ascii_lowercase()
                            .contains(&query))
                {
                    grouped
                        .entry(sidebar_class(weapon))
                        .or_default()
                        .push((index, components));
                }
            }
            for (class, weapons) in grouped {
                let branch = WeaponBranch::ComponentClass(class);
                items.push(SidebarRow::Branch(branch, class.label().into(), 10.));
                if query.is_empty() && self.collapsed_weapon_nodes.contains(&branch) {
                    continue;
                }
                for (index, components) in weapons {
                    let branch = WeaponBranch::ComponentWeapon(index);
                    items.push(SidebarRow::Branch(
                        branch,
                        project.weapons[index].info.field("Name").into(),
                        20.,
                    ));
                    if query.is_empty() && self.collapsed_weapon_nodes.contains(&branch) {
                        continue;
                    }
                    items.extend(components.into_iter().map(|id| {
                        SidebarRow::Entry(
                            id,
                            true,
                            project.components[id].info.field("Name").into(),
                            30.,
                        )
                    }));
                }
            }
            let unlinked: Vec<_> = project
                .components
                .iter()
                .enumerate()
                .filter(|(id, entry)| {
                    !linked.contains(id)
                        && (query.is_empty()
                            || entry
                                .info
                                .field("Name")
                                .to_ascii_lowercase()
                                .contains(&query))
                })
                .collect();
            if !unlinked.is_empty() {
                let branch = WeaponBranch::UnlinkedComponents;
                items.push(SidebarRow::Branch(
                    branch,
                    "Unlinked components".into(),
                    10.,
                ));
                if !query.is_empty() || !self.collapsed_weapon_nodes.contains(&branch) {
                    items.extend(unlinked.into_iter().map(|(id, entry)| {
                        SidebarRow::Entry(id, true, entry.info.field("Name").into(), 20.)
                    }));
                }
            }
        }
        if self.advanced {
            items.push(SidebarRow::Header("RESOURCE FILES"));
            items.extend(files.keys().cloned().map(SidebarRow::File));
            if !project.assets.is_empty() {
                items.push(SidebarRow::Header("STREAM"));
                items.extend(project.assets.iter().cloned().map(SidebarRow::Asset));
            }
        }
        let rows = std::sync::Arc::new(items);
        self.render_cache.sidebar.replace(Some((key, rows.clone())));
        rows
    }

    fn sidebar(
        &self,
        project: &WeaponPackProject,
        files: &std::collections::BTreeMap<String, String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let items = self.sidebar_rows(project, files);
        let row_count = items.len();
        let rows = uniform_list(
            "tree",
            items.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let row = match &items[index] {
                            SidebarRow::Header(label) => {
                                div().px_2().child(heading(label)).into_any_element()
                            }
                            SidebarRow::WeaponGroup(patch, title) => {
                                let slot = usize::from(*patch);
                                let collapsed = this.collapsed_weapons[slot]
                                    && this.weapon_filter.trim().is_empty();
                                control(
                                    ("weapon-group", slot),
                                    format!("{} {title}", if collapsed { "▸" } else { "▾" }),
                                )
                                .text_size(px(11.))
                                .text_color(rgb(theme_color(MUTED)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.collapsed_weapons[slot] = !this.collapsed_weapons[slot];
                                    cx.notify();
                                }))
                                .on_mouse_up(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                                        this.begin_sidebar_folder(
                                            slot != 0,
                                            None,
                                            event.position,
                                            window,
                                            cx,
                                        );
                                    }),
                                )
                                .into_any_element()
                            }
                            SidebarRow::Branch(branch, title, indent) => {
                                let branch = *branch;
                                let collapsed = this.collapsed_weapon_nodes.contains(&branch)
                                    && this.weapon_filter.trim().is_empty();
                                bare_control(("weapon-branch", index), "")
                                    .w_full()
                                    .h(px(28.))
                                    .pl(px(*indent))
                                    .gap_1()
                                    .child(if collapsed { "▸" } else { "▾" })
                                    .child(icon(match branch {
                                        WeaponBranch::Class(_, class)
                                        | WeaponBranch::ComponentClass(class) => {
                                            archetype_icon(class)
                                        }
                                        WeaponBranch::ComponentWeapon(_) => "weapon",
                                        WeaponBranch::UnlinkedComponents => "mesh",
                                        WeaponBranch::Folder(_) => "folder",
                                    }))
                                    .child(div().truncate().child(title.clone()))
                                    .hover(|row| row.bg(rgb(theme_color(HOVER))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.collapsed_weapon_nodes.remove(&branch) {
                                            this.collapsed_weapon_nodes.insert(branch);
                                        }
                                        cx.notify();
                                    }))
                                    .when(matches!(branch, WeaponBranch::Class(..)), |row| {
                                        row.on_mouse_up(
                                            MouseButton::Right,
                                            cx.listener(
                                                move |this, event: &MouseUpEvent, window, cx| {
                                                    if let WeaponBranch::Class(patch, class) =
                                                        branch
                                                    {
                                                        this.begin_sidebar_folder(
                                                            patch,
                                                            Some(class),
                                                            event.position,
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                },
                                            ),
                                        )
                                    })
                                    .when(matches!(branch, WeaponBranch::Folder(_)), |row| {
                                        row.drag_over::<WeaponDrag>(|row, _, _, _| {
                                            row.bg(rgb(theme_color(INPUT)))
                                                .text_color(rgb(theme_color(ACCENT)))
                                        })
                                        .on_drop(
                                            cx.listener(move |this, drag: &WeaponDrag, _, cx| {
                                                if let WeaponBranch::Folder(folder) = branch {
                                                    let result = this.organise_weapon_from(
                                                        drag.index,
                                                        None,
                                                        Some(folder),
                                                    );
                                                    this.report(result, cx);
                                                }
                                            }),
                                        )
                                    })
                                    .into_any_element()
                            }
                            SidebarRow::Entry(index, components, name, indent) => this
                                .entry_row(*index, *components, name, cx)
                                .pl(px(*indent))
                                .into_any_element(),
                            SidebarRow::File(name) => {
                                let file = name.clone();
                                bare_control(("file", index), "")
                                    .gap_2()
                                    .child(icon("file"))
                                    .child(name.clone())
                                    .hover(|row| row.bg(rgb(theme_color(HOVER))))
                                    .font_family(MONO)
                                    .text_size(px(11.))
                                    .when(
                                        this.drawer.as_ref() == Some(&Drawer::File(name.clone())),
                                        |row| row.bg(rgb(theme_color(HOVER))),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.show(Drawer::File(file.clone()));
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            }
                            SidebarRow::Asset(name) => div()
                                .px_2()
                                .truncate()
                                .font_family(MONO)
                                .text_size(px(11.))
                                .text_color(rgb(theme_color(MUTED)))
                                .child(div().flex().gap_2().child(icon("mesh")).child(name.clone()))
                                .into_any_element(),
                        };
                        div()
                            .w(px(243.))
                            .h(px(34.))
                            .px_1()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(row)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.weapon_scroll)
        .flex_1()
        .min_h_0();
        let mut asset_tools = div().flex().flex_wrap().gap_1();
        let models = project
            .assets
            .iter()
            .filter(|name| name.to_ascii_lowercase().ends_with(".ydr"))
            .count();
        let textures = project.assets.len() - models;
        if !project.assets.is_empty() {
            asset_tools =
                asset_tools.child(Self::action("↗ Asset folder", Self::open_asset_folder, cx));
        }
        div()
            .w(px(244.))
            .flex_shrink_0()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_r_1()
            .border_color(rgb(theme_color(LINE)))
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(theme_color(LINE)))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(heading("PROJECT"))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child(format!("{models} .ydr / {textures} .ytd")),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(project.name.clone()),
                    )
                    .child(
                        div()
                            .mt_2()
                            .flex()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                Self::action("Add Weapon", Self::start_weapon_draft, cx)
                                    .w_full()
                                    .justify_center(),
                            )
                            .child(Self::action("＋ Metadata", Self::add_metadata, cx))
                            .child(Self::action("＋ Assets", Self::add_assets, cx)),
                    ),
            )
            .when(!project.assets.is_empty(), |sidebar| {
                sidebar.child(
                    asset_tools
                        .px_3()
                        .border_b_1()
                        .border_color(rgb(theme_color(LINE))),
                )
            })
            .child(
                div().px_3().py_2().child(
                    div()
                        .id("weapon-filter")
                        .track_focus(&self.filter_focus)
                        .px_2()
                        .h(px(30.))
                        .flex()
                        .items_center()
                        .border_1()
                        .border_color(rgb(theme_color(LINE)))
                        .focus(|style| style.border_color(rgb(theme_color(ACCENT))))
                        .cursor_text()
                        .gap_2()
                        .child(icon("search"))
                        .text_color(rgb(if self.weapon_filter.is_empty() {
                            MUTED
                        } else {
                            FG
                        }))
                        .child(div().flex_1().min_w_0().truncate().child(
                            if self.weapon_filter.is_empty() {
                                "Filter weapons…".into()
                            } else {
                                self.weapon_filter.clone()
                            },
                        ))
                        .when(self.weapon_filter.is_empty(), |field| {
                            field.child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child(format!("{SHORTCUT_KEY}+F")),
                            )
                        })
                        .when(!self.weapon_filter.is_empty(), |field| {
                            field.child(control("clear-filter", "×").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.weapon_filter.clear();
                                    this.weapon_scroll.scroll_to_item(0, ScrollStrategy::Top);
                                    window.focus(&this.filter_focus, cx);
                                    cx.notify();
                                },
                            )))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.focus(&this.filter_focus, cx);
                            cx.notify();
                        })),
                ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pb_2()
                    .child(rows)
                    .child(sidebar_scrollbar(row_count, self.weapon_scroll.clone())),
            )
    }

    fn copy_entry_values(&mut self, hashes: bool, cx: &mut Context<Self>) {
        let Some((_, project)) = &self.project else {
            return;
        };
        let mut selected = self.selected_entries.clone();
        if selected.is_empty() {
            selected.insert((self.components, self.selected));
        }
        let values: Vec<_> = selected
            .into_iter()
            .filter_map(|(component, index)| {
                let node = if component {
                    &project.components.get(index)?.info
                } else {
                    &project.weapons.get(index)?.info
                };
                let name = node.field("Name");
                Some(if hashes {
                    format!("0x{:08X}", vweapons_core::hash_name(name))
                } else {
                    name.to_owned()
                })
            })
            .collect();
        if !values.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(values.join("\n")));
            self.status = format!(
                "Copied {} {}",
                values.len(),
                if hashes { "game hashes" } else { "game IDs" }
            );
        }
        self.entry_menu = None;
        cx.notify();
    }

    fn begin_sidebar_folder(
        &mut self,
        patch: bool,
        class: Option<Archetype>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.entry_menu = Some(position);
        self.organise_menu = Some(OrganiseMenu::NewFolder {
            patch,
            class,
            name: String::new(),
            replace: false,
        });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn create_sidebar_folder(&mut self) -> Result<()> {
        ensure!(
            !self.busy && !self.transferring,
            "Wait for the current project operation"
        );
        let Some(OrganiseMenu::NewFolder {
            patch, class, name, ..
        }) = &self.organise_menu
        else {
            return Ok(());
        };
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 60,
            "Enter a folder name of 1 to 60 characters"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        ensure!(
            !project
                .weapon_folders
                .iter()
                .any(|folder| folder.patch == *patch
                    && folder.class == *class
                    && folder.name.eq_ignore_ascii_case(name)),
            "A folder with that name already exists here"
        );
        project.weapon_folders.push(vweapons_core::WeaponFolder {
            name: name.into(),
            patch: *patch,
            class: *class,
        });
        self.collapsed_weapons[usize::from(*patch)] = false;
        if let Some(class) = class {
            self.collapsed_weapon_nodes
                .remove(&WeaponBranch::Class(*patch, *class));
        }
        self.entry_menu = None;
        self.organise_menu = None;
        self.render_cache.clear();
        self.save()
    }

    fn organise_weapon(
        &mut self,
        change_class: Option<Option<Archetype>>,
        folder: Option<usize>,
    ) -> Result<()> {
        self.organise_weapon_from(self.selected, change_class, folder)
    }

    fn organise_weapon_from(
        &mut self,
        source: usize,
        change_class: Option<Option<Archetype>>,
        folder: Option<usize>,
    ) -> Result<()> {
        ensure!(
            !self.busy && !self.transferring,
            "Wait for the current project operation"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let patch = project
            .weapons
            .get(source)
            .context("Select a weapon first")?
            .patch;
        if let Some(folder) = folder {
            let target = project
                .weapon_folders
                .get(folder)
                .context("Folder no longer exists")?;
            ensure!(
                target.patch == patch,
                "Drop weapons into a folder in the same top-level group"
            );
        }
        let move_selection = self.selected_entries.contains(&(false, source));
        let project: &mut WeaponPackProject = project;
        for (index, weapon) in project.weapons.iter_mut().enumerate() {
            if weapon.patch != patch
                || (index != source
                    && !(move_selection && self.selected_entries.contains(&(false, index))))
            {
                continue;
            }
            if let Some(class) = change_class {
                weapon.sidebar_class = class;
                if weapon
                    .sidebar_folder
                    .and_then(|id| project.weapon_folders.get(id))
                    .and_then(|folder| folder.class)
                    .is_some_and(|class| class != sidebar_class(weapon))
                {
                    weapon.sidebar_folder = None;
                }
            } else {
                weapon.sidebar_folder = folder;
                if let Some(class) = folder
                    .and_then(|id| project.weapon_folders.get(id))
                    .and_then(|folder| folder.class)
                {
                    weapon.sidebar_class = Some(class);
                }
            }
            self.collapsed_weapons[usize::from(patch)] = false;
            self.collapsed_weapon_nodes
                .remove(&WeaponBranch::Class(patch, sidebar_class(weapon)));
            if let Some(id) = weapon.sidebar_folder {
                self.collapsed_weapon_nodes
                    .remove(&WeaponBranch::Folder(id));
            }
        }
        self.entry_menu = None;
        self.organise_menu = None;
        self.render_cache.clear();
        self.save()
    }

    fn organisation_panel(&self, menu: &OrganiseMenu, cx: &mut Context<Self>) -> Div {
        let panel = div()
            .w(px(250.))
            .p_2()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_1()
            .border_color(rgb(theme_color(LINE)))
            .rounded_lg();
        let Some((_, project)) = &self.project else {
            return panel;
        };
        match menu {
            OrganiseMenu::Class => {
                let current = project
                    .weapons
                    .get(self.selected)
                    .and_then(|entry| entry.sidebar_class);
                panel.child(heading("SIDEBAR CLASS")).children(
                    std::iter::once(None)
                        .chain(Archetype::ALL.into_iter().map(Some))
                        .enumerate()
                        .map(|(id, class)| {
                            control(
                                ("choose-class", id),
                                format!(
                                    "{}{}",
                                    if class == current { "✓ " } else { "" },
                                    class.map_or("Automatic", Archetype::label)
                                ),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let result = this.organise_weapon(Some(class), None);
                                    this.report(result, cx);
                                },
                            ))
                        }),
                )
            }
            OrganiseMenu::Move => {
                let Some(entry) = project.weapons.get(self.selected) else {
                    return panel;
                };
                let patch = entry.patch;
                panel
                    .child(heading("MOVE TO FOLDER"))
                    .child(
                        control("remove-folder", "No folder (show in class)").on_click(
                            cx.listener(|this, _, _, cx| {
                                let result = this.organise_weapon(None, None);
                                this.report(result, cx);
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id("weapon-folder-list")
                            .max_h(px(260.))
                            .overflow_y_scroll()
                            .children(
                                project
                                    .weapon_folders
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, folder)| folder.patch == patch)
                                    .map(|(id, folder)| {
                                        control(
                                            ("choose-folder", id),
                                            folder.class.map_or_else(
                                                || folder.name.clone(),
                                                |class| {
                                                    format!("{} / {}", class.label(), folder.name)
                                                },
                                            ),
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let result = this.organise_weapon(None, Some(id));
                                                this.report(result, cx);
                                            }),
                                        )
                                    }),
                            ),
                    )
            }
            OrganiseMenu::NewFolder { name, class, .. } => panel
                .child(heading("NEW FOLDER"))
                .child(
                    div()
                        .pt_2()
                        .child(class.map_or("Folder at group level", Archetype::label)),
                )
                .child(
                    div()
                        .id("weapon-folder-name")
                        .cursor_text()
                        .on_click(cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
                        .my_2()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(theme_color(INPUT)))
                        .child(if name.is_empty() {
                            "Type a folder name".into()
                        } else {
                            format!("{name}|")
                        }),
                )
                .child(
                    control("create-weapon-folder", "Create folder").on_click(cx.listener(
                        |this, _, _, cx| {
                            let result = this.create_sidebar_folder();
                            this.report(result, cx);
                        },
                    )),
                ),
        }
    }

    fn entry_context_menu(
        &self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if let Some(state) = &self.organise_menu {
            let panel = div()
                .id("weapon-organisation")
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.entry_menu = None;
                    this.organise_menu = None;
                    cx.notify();
                }))
                .child(self.organisation_panel(state, cx));
            return deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            )
            .with_priority(2);
        }
        let menu = div()
            .id("entry-context")
            .occlude()
            .w(px(208.))
            .p_1()
            .bg(rgb(theme_color(CHROME)))
            .border_1()
            .border_color(rgb(theme_color(LINE)))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.entry_menu = None;
                cx.notify();
            }))
            .child(
                control("copy-entry-id", "Copy game ID")
                    .on_click(cx.listener(|this, _, _, cx| this.copy_entry_values(false, cx))),
            )
            .child(
                control("copy-entry-hash", "Copy hash")
                    .on_click(cx.listener(|this, _, _, cx| this.copy_entry_values(true, cx))),
            )
            .child(
                control("edit-entry-id", "Rename game ID").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.entry_menu = None;
                        if let Some((index, node)) = this.entry().and_then(|entry| {
                            entry
                                .children
                                .iter()
                                .enumerate()
                                .find(|(_, node)| node.tag == "Name")
                        }) {
                            this.edit = Some((vec![index], None, node.text.clone()));
                            this.open_section = Some(Section::General);
                            this.replace_on_type = true;
                            this.choices_open = false;
                            window.focus(&this.focus, cx);
                        }
                        cx.notify();
                    },
                )),
            )
            .when(!self.components, |menu| {
                menu.child(control("change-sidebar-class", "Change class...").on_click(
                    cx.listener(|this, _, window, cx| {
                        this.organise_menu = Some(OrganiseMenu::Class);
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }),
                ))
                .child(
                    control("move-sidebar-folder", "Move to folder...").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.organise_menu = Some(OrganiseMenu::Move);
                            window.focus(&this.focus, cx);
                            cx.notify();
                        },
                    )),
                )
                .child(
                    control("duplicate-entry", "Duplicate").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.entry_menu = None;
                            let result = this.duplicate_selected_weapon();
                            this.report(result, cx);
                        },
                    )),
                )
                .child(control("delete-entry", "Delete…").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.entry_menu = None;
                        let result = this.delete_selected_weapon();
                        this.report(result, cx);
                    },
                )))
            })
            .child(
                control(
                    "reveal-entry",
                    if cfg!(target_os = "macos") {
                        "Reveal assets in Finder"
                    } else {
                        "Reveal assets in Explorer"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.entry_menu = None;
                    let result = this.reveal_entry_asset();
                    this.report(result, cx);
                })),
            );
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.))
                .child(menu),
        )
        .with_priority(2)
    }
    fn entry_row(
        &self,
        index: usize,
        components: bool,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = if name.is_empty() { "(unnamed)" } else { name };
        let selected = self.selected_entries.contains(&(components, index))
            || (self.selected == index && self.components == components);
        let dirty = self.dirty_entries.contains(&(components, index))
            || (self.components == components
                && self.selected == index
                && self.edit.is_some()
                && !self.replace_on_type
                && !self.choices_open);
        bare_control((if components { "component" } else { "weapon" }, index), "")
            .w_full()
            .relative()
            .h(px(34.))
            .px_3()
            .group("weapon-row")
            .gap_2()
            .text_size(px(if components { 13. } else { 14. }))
            .child(
                icon(if components {
                    "mesh"
                } else {
                    self.project
                        .as_ref()
                        .and_then(|(_, project)| project.weapons.get(index))
                        .map_or("weapon", |entry| archetype_icon(sidebar_class(entry)))
                })
                .size(px(if components { 14. } else { 16. })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(!components, |label| {
                        label.group_hover("weapon-row", |style| style.pr(px(61.)))
                    })
                    .child(label.to_owned()),
            )
            .when(!components, |row| {
                row.on_drag(
                    WeaponDrag {
                        index,
                        name: label.to_owned(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
            })
            .when(dirty, |row| {
                row.child(div().text_color(rgb(theme_color(ACCENT))).child("●"))
            })
            .when(selected, |row| {
                row.bg(rgb(theme_color(HOVER)))
                    .text_color(rgb(theme_color(ACCENT)))
            })
            .hover(|row| row.bg(rgb(theme_color(HOVER))))
            .when(!components, |row| {
                row.child(
                    div()
                        .absolute()
                        .right(px(6.))
                        .flex()
                        .gap_1()
                        .invisible()
                        .group_hover("weapon-row", |style| style.visible())
                        .children(
                            [(false, "copy", "Duplicate"), (true, "delete", "Delete")].map(
                                |(remove, glyph, title)| {
                                    bare_control((title, index), "")
                                        .size(px(28.))
                                        .px_0()
                                        .justify_center()
                                        .child(icon(glyph))
                                        .hover(|button| button.bg(rgb(theme_color(INPUT))))
                                        .tooltip(move |_, cx| {
                                            cx.new(|_| FullValueTooltip(title.into())).into()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.selected = index;
                                            this.components = false;
                                            this.edit = None;
                                            this.choices_open = false;
                                            this.preview = None;
                                            let result = if remove {
                                                this.delete_selected_weapon()
                                            } else {
                                                this.duplicate_selected_weapon()
                                            };
                                            this.report(result, cx);
                                        }))
                                },
                            ),
                        ),
                )
            })
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                    if !this.selected_entries.contains(&(components, index)) {
                        this.selected_entries.clear();
                        this.selected_entries.insert((components, index));
                    }
                    this.selected = index;
                    this.components = components;
                    this.edit = None;
                    this.choices_open = false;
                    this.preview = None;
                    this.menu = None;
                    this.organise_menu = None;
                    this.entry_menu = Some(event.position);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if shortcut_modifier(&event.modifiers()) {
                    if this.selected_entries.is_empty() {
                        this.selected_entries
                            .insert((this.components, this.selected));
                    }
                    if !this.selected_entries.insert((components, index)) {
                        this.selected_entries.remove(&(components, index));
                    }
                } else {
                    this.selected_entries.clear();
                    this.selected_entries.insert((components, index));
                }
                this.selected = index;
                this.components = components;
                this.edit = None;
                this.choices_open = false;
                this.preview = None;
                cx.notify();
            }))
    }
    fn section_properties(&self, node: &Node, section: Section) -> Properties {
        let key = (self.selected, self.components, self.advanced);
        let mut cache = self.render_cache.inspector.borrow_mut();
        if cache.selection != Some(key) {
            *cache = InspectorCache {
                selection: Some(key),
                ..InspectorCache::default()
            };
        }
        if let Some(properties) = &cache.sections[section as usize] {
            return properties.clone();
        }
        let mut values = Vec::new();
        for (index, child) in node.children.iter().enumerate() {
            let tag = child.tag.as_str();
            let visible = if section == Section::Ammo {
                ammo_field(tag)
            } else if !self.advanced || section == Section::Effects {
                simple_field(self.components, section, tag)
            } else {
                self.components || section == Section::All || section == Section::of(tag)
            };
            let featured_stat = matches!(
                tag,
                "Damage" | "TimeBetweenShots" | "WeaponRange" | "ReloadTimeMP" | "ReloadTimeSP"
            );
            if visible
                && (section == Section::All
                    || (!featured_stat && (section != Section::Ballistics || !ammo_field(tag))))
            {
                fields(child, &mut vec![index], tag, &mut values);
            }
        }
        if !self.components && section == Section::Aim {
            values.sort_by_key(|(path, _, _, _)| aim_group(&node.children[path[0]].tag).0);
        }
        if !self.components && section == Section::Ballistics {
            values.sort_by_key(|(path, _, _, _)| ballistics_group(&node.children[path[0]].tag).0);
        }
        let values = std::sync::Arc::new(values);
        cache.sections[section as usize] = Some(values.clone());
        values
    }

    fn section_form(&self, node: &Node, section: Section, cx: &mut Context<Self>) -> Div {
        let mut form = div().w_full().max_w(px(640.)).px_2();
        let values = self.section_properties(node, section);
        let mut last_group = String::new();
        let start_index = section as usize * 10_000;
        let mut index = start_index;
        for values in values.chunk_by(|left, right| left.0 == right.0) {
            let (path, _, label, _) = &values[0];
            let tag = &node.children[path[0]].tag;
            let label = label
                .split_once(" · ")
                .map_or(label.as_str(), |(field, _)| field);
            let (parent, field) = label.rsplit_once(" / ").unwrap_or(("", label));
            let group = if !parent.is_empty() {
                parent
            } else if !self.components && section == Section::Aim {
                aim_group(tag).1
            } else if !self.components && section == Section::Ballistics {
                ballistics_group(tag).1
            } else {
                ""
            };
            if last_group != group && !group.is_empty() {
                form = form.child(
                    div()
                        .mt(px(16.))
                        .mb_1()
                        .text_size(px(14.))
                        .font_family(MONO)
                        .text_color(rgb(theme_color(ACCENT)))
                        .child(group.to_owned()),
                );
            }
            last_group = group.to_owned();
            let vector = values.iter().any(|(_, _, label, _)| {
                label
                    .rsplit_once(" · ")
                    .is_some_and(|(_, key)| matches!(key, "x" | "y" | "z"))
            });
            let mut inputs = div()
                .flex()
                .gap_1()
                .items_center()
                .when(vector, |row| row.w_full().flex_wrap())
                .when(!vector, |row| row.flex_shrink_0());
            for (path, attr, label, value) in values {
                let axis = label.rsplit_once(" · ").and_then(|(_, key)| match key {
                    "x" => Some("X"),
                    "y" => Some("Y"),
                    "z" => Some("Z"),
                    _ => None,
                });
                let active = self
                    .edit
                    .as_ref()
                    .filter(|(current, key, _)| !self.rpm_edit && current == path && key == attr);
                let choices = field_choices(tag, value);
                let audio = tag == "Audio";
                let display = if let Some((_, _, text)) = active.filter(|_| !self.choices_open) {
                    text.clone()
                } else if !choices.is_empty() {
                    let label = if audio { sound_label(value) } else { value };
                    format!("{label} ▾")
                } else if value.is_empty() {
                    "—".into()
                } else {
                    display_number(value)
                };
                let popup =
                    (active.is_some() && self.choices_open && !choices.is_empty()).then(|| {
                        let mut menu = div()
                            .id("field-choice-menu")
                            .occlude()
                            .flex()
                            .flex_col()
                            .w(px(210.))
                            .max_h(px(310.))
                            .overflow_y_scroll()
                            .p_1()
                            .bg(rgb(theme_color(SIDEBAR)))
                            .border_1()
                            .border_color(rgb(theme_color(LINE)))
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.choices_open = false;
                                this.edit = None;
                                cx.notify();
                            }));
                        for (option, choice) in choices.iter().enumerate() {
                            let selected = choice.eq_ignore_ascii_case(value);
                            let choice = choice.to_string();
                            let label = if audio {
                                sound_label(&choice).to_owned()
                            } else {
                                choice.clone()
                            };
                            let item = control(("choice", option), label)
                                .justify_between()
                                .when(selected, |item| {
                                    item.bg(rgb(theme_color(HOVER)))
                                        .text_color(rgb(theme_color(ACCENT)))
                                        .child("✓")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some((_, _, value)) = &mut this.edit {
                                        value.clone_from(&choice);
                                    }
                                    let result = this.apply();
                                    this.report(result, cx);
                                }));
                            menu = menu.child(item);
                        }
                        if audio {
                            menu = menu.child(
                                control("custom-sound", "Enter a custom sound set").on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.choices_open = false;
                                        this.replace_on_type = true;
                                        window.focus(&this.focus, cx);
                                        cx.notify();
                                    }),
                                ),
                            );
                        }
                        div().absolute().left_0().top(px(40.)).child(
                            deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu))
                                .with_priority(1),
                        )
                    });
                let has_choices = !choices.is_empty();
                let (path, attr, value) = (path.clone(), *attr, value.clone());
                let numeric = (attr.is_some() && axis.is_none())
                    .then(|| value.parse::<f64>().ok())
                    .flatten()
                    .filter(|value| value.is_finite());
                let scrub_handle = numeric.map(|number| {
                    let path = path.clone();
                    let raw = value.clone();
                    let decimals = if value.contains('.') {
                        if axis.is_some() { 3 } else { 2 }
                    } else {
                        0
                    };
                    div()
                        .id(("scrub", index))
                        .absolute()
                        .right_1()
                        .top_0()
                        .bottom_0()
                        .w(px(15.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(theme_color(MUTED)))
                        .text_size(px(14.))
                        .cursor_col_resize()
                        .hover(|handle| handle.text_color(rgb(theme_color(ACCENT))))
                        .child("↔")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                this.edit = Some((path.clone(), attr, raw.clone()));
                                this.replace_on_type = false;
                                this.choices_open = false;
                                this.rpm_edit = false;
                                this.scrub = Some(Scrub {
                                    origin: event.position.x,
                                    initial: number,
                                    step: 10_f64.powi(-(decimals as i32)),
                                    decimals,
                                    moved: false,
                                });
                                window.focus(&this.focus, cx);
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                });
                inputs = inputs.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .when_some(axis, |input, axis| {
                            input.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child(axis),
                            )
                        })
                        .child(
                            div()
                                .relative()
                                .child(
                                    value_field(
                                        index,
                                        display,
                                        if axis.is_some() { 88. } else { 180. },
                                        active.is_some() && !self.choices_open,
                                        self.replace_on_type,
                                        axis.is_none().then(|| field_unit(field)).flatten(),
                                    )
                                    .when(numeric.is_some(), |field| field.pr(px(19.)))
                                    .overflow_hidden()
                                    .bg(rgb(theme_color(INPUT)))
                                    .border_1()
                                    .border_color(rgb(theme_color(if active.is_some() {
                                        FOCUS
                                    } else {
                                        LINE
                                    })))
                                    .font_family(MONO)
                                    .text_size(px(15.))
                                    .when(!value.is_empty() && active.is_none(), |field| {
                                        let full_value = value.clone();
                                        field.tooltip(move |_, cx| {
                                            cx.new(|_| FullValueTooltip(full_value.clone())).into()
                                        })
                                    })
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            if this.rpm_edit
                                                || this.edit.as_ref().is_none_or(
                                                    |(current, key, _)| {
                                                        current != &path || *key != attr
                                                    },
                                                )
                                            {
                                                this.edit =
                                                    Some((path.clone(), attr, value.clone()));
                                                this.replace_on_type = true;
                                            }
                                            this.choices_open = has_choices;
                                            this.rpm_edit = false;
                                            this.preview = None;
                                            window.focus(&this.focus, cx);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .children(scrub_handle)
                                .children(popup),
                        ),
                );
                index += 1;
            }
            form = form.child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .when(vector, |row| row.flex_col().items_start().gap_1().py_2())
                    .min_h(px(if self.preferences.compact { 40. } else { 46. }))
                    .border_b_1()
                    .border_color(rgb(theme_color(HAIRLINE)))
                    .child(
                        div()
                            .id(("property-label", index))
                            .flex_1()
                            .min_w_0()
                            .py_1()
                            .text_size(px(14.))
                            .child(field_label(field))
                            .when(self.advanced, |label| {
                                label.tooltip({
                                    let tag = format!("<{field}>");
                                    move |_, cx| cx.new(|_| FullValueTooltip(tag.clone())).into()
                                })
                            }),
                    )
                    .child(inputs),
            );
        }
        if index == start_index {
            form = form.child(
                div()
                    .py_2()
                    .text_color(rgb(theme_color(MUTED)))
                    .child("This entry has no fields in this section."),
            );
        }
        form
    }

    fn selected_xml(&self) -> Option<String> {
        let entry = self.entry()?;
        let Some((path, attribute, value)) = self
            .edit
            .as_ref()
            .filter(|_| !self.choices_open && !self.replace_on_type)
        else {
            return entry.xml().ok();
        };
        let mut draft = entry.clone();
        let mut node = &mut draft;
        for &index in path {
            node = node.children.get_mut(index)?;
        }
        if let Some(attribute) = attribute {
            let formatted = if self.rpm_edit {
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|rpm| rpm.is_finite() && *rpm > 0.)
                    .map(|rpm| format!("{:.6}", 60. / rpm))
            } else {
                None
            };
            node.attributes
                .get_mut(*attribute)?
                .1
                .clone_from(formatted.as_ref().unwrap_or(value));
        } else {
            node.text.clone_from(value);
        }
        draft.xml().ok()
    }
    fn update_preview(&mut self, drawer: Option<&Drawer>) {
        let Some(drawer) = drawer else {
            self.preview = None;
            return;
        };
        if self
            .preview
            .as_ref()
            .is_some_and(|(cached, _, _)| cached == drawer)
        {
            return;
        }
        let text = match drawer {
            Drawer::SelectedXml => self
                .selected_xml()
                .unwrap_or_else(|| "Select an entry to preview its XML.".into()),
            Drawer::File(name) => self
                .files
                .get(name)
                .cloned()
                .unwrap_or_else(|| "Output is unavailable. Check validation.".into()),
            Drawer::Validation if self.diagnostics.is_empty() => {
                "✓ No metadata issues found".into()
            }
            Drawer::Validation => self.diagnostics.join("\n"),
        };
        let lines: Vec<_> = text.lines().map(str::to_owned).collect();
        let widest = lines
            .iter()
            .enumerate()
            .max_by_key(|(_, line)| line.len())
            .map_or(0, |(index, _)| index);
        self.preview = Some((drawer.clone(), std::sync::Arc::new(lines), widest));
    }
    fn validation_panel(&self) -> Stateful<Div> {
        let mut panel = div()
            .id("validation-issues")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(12.));
        if self.diagnostics.is_empty() {
            return panel.child("No issues found.");
        }
        let (textures, other): (Vec<_>, Vec<_>) = self
            .diagnostics
            .iter()
            .partition(|issue| missing_texture_model(issue).is_some());
        if !textures.is_empty() {
            panel = panel
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                    "{} {} without embedded or matching external textures",
                    textures.len(),
                    if textures.len() == 1 {
                        "model is"
                    } else {
                        "models are"
                    }
                )))
                .child(
                    div()
                        .text_color(rgb(theme_color(MUTED)))
                        .child("A model may use a shared texture file or need no textures."),
                );
            for model in textures
                .into_iter()
                .filter_map(|issue| missing_texture_model(issue))
            {
                panel = panel.child(
                    div()
                        .px_2()
                        .border_l_1()
                        .border_color(rgb(theme_color(LINE)))
                        .font_family(MONO)
                        .text_size(px(11.))
                        .child(model.to_owned()),
                );
            }
        }
        for issue in other {
            panel = panel.child(
                div()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(theme_color(LINE)))
                    .child(issue.clone()),
            );
        }
        panel
    }
    fn drawer(&self, drawer: &Drawer, cx: &mut Context<Self>) -> Div {
        let title = match drawer {
            Drawer::SelectedXml => "Selected XML",
            Drawer::File(name) => name,
            Drawer::Validation => "Validation",
        }
        .to_owned();
        let (lines, widest) = self
            .preview
            .as_ref()
            .map(|(_, lines, widest)| (lines.clone(), *widest))
            .unwrap_or_default();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_l_1()
            .border_color(rgb(theme_color(LINE)))
            .child(
                div()
                    .h(px(38.))
                    .px_3()
                    .flex()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(rgb(theme_color(LINE)))
                    .child(div().flex().items_center().gap_2().min_w_0().child(icon("code")).child(div().truncate().child(title)))
                    .when(!matches!(drawer, Drawer::Validation), |bar| {
                        bar.child(
                            div()
                                .flex()
                                .items_center()
                                .child(control("preview-xml", "XML").when(matches!(drawer, Drawer::SelectedXml), |tab| tab.bg(rgb(theme_color(HOVER))).text_color(rgb(theme_color(ACCENT)))).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.drawer = Some(Drawer::SelectedXml);
                                        cx.notify();
                                    },
                                )))
                                .child(control("preview-lua", "Manifest").when(matches!(drawer, Drawer::File(name) if name == "fxmanifest.lua"), |tab| tab.bg(rgb(theme_color(HOVER))).text_color(rgb(theme_color(ACCENT)))).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.drawer = Some(Drawer::File("fxmanifest.lua".into()));
                                        cx.notify();
                                    },
                                )))
                                .child(bare_control("copy-preview", "").gap_2().child(icon("copy")).child("Copy").hover(|button| button.bg(rgb(theme_color(HOVER)))).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some((_, lines, _)) = &this.preview {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                lines.join("\n"),
                                            ));
                                            this.status = "Preview copied".into();
                                            cx.notify();
                                        }
                                    },
                                ))),
                        )
                    })
                    .child(control("close-drawer", "×").on_click(cx.listener(|this, _, _, cx| {
                        this.drawer = None;
                        cx.notify();
                    }))),            )
            .child(if matches!(drawer, Drawer::Validation) {
                self.validation_panel().into_any_element()
            } else {
                uniform_list("drawer-scroll", lines.len(), move |range, _, _| {
                    range
                        .map(|index| {
                            let line = &lines[index];
                            let color = if line.trim_start().starts_with('<')
                                || line.trim_start().starts_with("data_file")
                            {
                                ACCENT
                            } else {
                                FG
                            };
                            div()
                                .h(px(18.))
                                .px_3()
                                .flex()
                                .gap_2()
                                .whitespace_nowrap()
                                .child(
                                    div()
                                        .w(px(36.))
                                        .flex_shrink_0()
                                        .text_color(rgb(theme_color(MUTED)))
                                        .child((index + 1).to_string()),
                                )
                                .child(div().text_color(rgb(color)).child(highlight_line(line)))
                        })
                        .collect()
                })
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(Some(widest))
                .flex_1()
                .min_h_0()
                .font_family(MONO)
                .text_size(px(11.))
                .into_any_element()
            })
    }
}

fn missing_texture_model(issue: &str) -> Option<&str> {
    let (model, _) = issue
        .strip_prefix("The model ")?
        .split_once(" has no matching external texture (")?;
    Some(model)
}
struct FullValueTooltip(String);

impl Render for FullValueTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(480.))
            .p_2()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_1()
            .border_color(rgb(theme_color(LINE)))
            .font_family(MONO)
            .text_size(px(12.))
            .text_color(rgb(theme_color(FG)))
            .child(self.0.clone())
    }
}
struct IssueTooltip(Vec<String>, usize);

impl Render for IssueTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(360.))
            .p_3()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_1()
            .border_color(rgb(theme_color(LINE)))
            .text_size(px(13.))
            .text_color(rgb(theme_color(FG)))
            .flex()
            .flex_col()
            .gap_2()
            .children(self.0.iter().map(|issue| div().child(format!("• {issue}"))))
            .child(
                div()
                    .text_color(rgb(theme_color(MUTED)))
                    .child(if self.1 == 0 {
                        "Click to open validation details.".to_owned()
                    } else {
                        format!("Click to see all issues ({} more).", self.1)
                    }),
            )
    }
}
fn highlight_line(line: &str) -> StyledText {
    let text = line.replace(' ', "\u{00a0}");
    let mut spans = Vec::new();
    let mut open = None;
    for (index, ch) in text.char_indices() {
        match open {
            Some((quote, start)) if ch == quote => {
                spans.push((
                    start..index + 1,
                    HighlightStyle {
                        color: Some(rgb(0xb3d89d).into()),
                        ..Default::default()
                    },
                ));
                open = None;
            }
            None if matches!(ch, '\'' | '"') => open = Some((ch, index)),
            _ => {}
        }
    }

    StyledText::new(text).with_highlights(spans)
}
const SOUND_SETS: &[(&str, &str)] = &[
    ("", "None"),
    ("AUDIO_ITEM_PISTOL", "Pistol"),
    ("AUDIO_ITEM_PISTOL50", "Pistol .50"),
    ("AUDIO_ITEM_APPISTOL", "AP Pistol"),
    ("AUDIO_ITEM_REVOLVER", "Heavy Revolver"),
    ("AUDIO_ITEM_SNSPISTOL", "SNS Pistol"),
    ("AUDIO_ITEM_COMBATPISTOL", "Combat Pistol"),
    ("AUDIO_ITEM_HEAVYPISTOL", "Heavy Pistol"),
    ("AUDIO_ITEM_MICROSMG", "Micro SMG"),
    ("AUDIO_ITEM_SMG", "SMG"),
    ("AUDIO_ITEM_ASSAULTRIFLE", "Assault Rifle"),
    ("AUDIO_ITEM_CARBINERIFLE", "Carbine Rifle"),
    ("AUDIO_ITEM_PUMPSHOTGUN", "Pump Shotgun"),
    ("AUDIO_ITEM_ASSAULTSHOTGUN", "Assault Shotgun"),
    ("AUDIO_ITEM_SNIPERRIFLE", "Sniper Rifle"),
    ("AUDIO_ITEM_HEAVYSNIPER", "Heavy Sniper"),
    ("AUDIO_ITEM_MG", "Machine Gun"),
    ("AUDIO_ITEM_COMBATMG", "Combat MG"),
];

fn sound_label(value: &str) -> &str {
    SOUND_SETS
        .iter()
        .find(|(sound, _)| sound.eq_ignore_ascii_case(value))
        .map_or(value, |(_, label)| *label)
}

fn field_choices(tag: &str, value: &str) -> Vec<&'static str> {
    if tag == "Audio" {
        return SOUND_SETS.iter().map(|(sound, _)| *sound).collect();
    }
    if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false") {
        return vec!["true", "false"];
    }
    let choices: &[&str] = match tag {
        "DamageType" => &["BULLET", "MELEE", "EXPLOSIVE", "FIRE", "ELECTRIC", "NONE"],
        "WeaponAttachBone" => &[
            "WAPClip",
            "WAPScop",
            "WAPScop_2",
            "WAPFlsh",
            "WAPFlshLasr",
            "WAPSupp",
            "WAPGrip",
            "WAPAttach",
        ],
        _ => &[],
    };
    if choices.contains(&value) {
        choices.to_vec()
    } else {
        Vec::new()
    }
}
fn archetype_icon(archetype: Archetype) -> &'static str {
    match archetype {
        Archetype::Pistol => "weapon",
        Archetype::Smg => "smg",
        Archetype::Rifle => "rifle",
        Archetype::Shotgun => "shotgun",
        Archetype::Sniper => "sniper",
        Archetype::Heavy => "heavy",
        Archetype::Melee => "melee",
        Archetype::Throwable => "ball",
    }
}

fn sidebar_class(entry: &vweapons_core::WeaponEntry) -> Archetype {
    entry
        .sidebar_class
        .unwrap_or_else(|| weapon_archetype(entry.template, &entry.info))
}

fn weapon_archetype(template: Option<Archetype>, entry: &Node) -> Archetype {
    template.unwrap_or_else(|| match entry.field("Group") {
        "GROUP_SMG" => Archetype::Smg,
        "GROUP_RIFLE" => Archetype::Rifle,
        "GROUP_SHOTGUN" => Archetype::Shotgun,
        "GROUP_SNIPER" => Archetype::Sniper,
        "GROUP_MG" | "GROUP_HEAVY" => Archetype::Heavy,
        "GROUP_MELEE" | "GROUP_UNARMED" => Archetype::Melee,
        "GROUP_THROWN" => Archetype::Throwable,
        _ => Archetype::Pistol,
    })
}
fn ammo_field(tag: &str) -> bool {
    tag.contains("Ammo")
        || tag.contains("Clip")
        || tag.contains("Reload")
        || matches!(tag, "BulletsInBatch" | "BatchSpread")
}
fn simple_field(component: bool, section: Section, tag: &str) -> bool {
    if component {
        return matches!(tag, "Name" | "Model" | "ClipSize" | "WeaponAttachBone");
    }
    match section {
        Section::Aim => aim_group(tag).0 < 4,
        Section::General => matches!(tag, "Name" | "Model" | "HumanNameHash" | "Audio"),
        Section::Ammo => ammo_field(tag),
        Section::Effects => matches!(
            tag,
            "Audio"
                | "Fx"
                | "EffectGroup"
                | "ImpactEffects"
                | "RecoilShakeHash"
                | "RecoilShakeHashFirstPerson"
        ),
        Section::Ballistics => matches!(
            tag,
            "Damage"
                | "DamageType"
                | "NetworkPlayerDamageModifier"
                | "NetworkPedDamageModifier"
                | "ForceHitPed"
                | "ClipSize"
                | "TimeBetweenShots"
                | "BulletsInBatch"
                | "Speed"
                | "WeaponRange"
                | "LockOnRange"
                | "DamageFallOffRangeMin"
                | "DamageFallOffRangeMax"
                | "DamageFallOffModifier"
                | "HeadShotDamageModifierPlayer"
                | "HitLimbsDamageModifier"
                | "ReloadTimeMP"
                | "ReloadTimeSP"
                | "AnimReloadRate"
        ),
        Section::Recoil => matches!(
            tag,
            "AccuracySpread"
                | "BatchSpread"
                | "AccurateModeAccuracyModifier"
                | "RunAndGunAccuracyModifier"
                | "RunAndGunAccuracyMinOverride"
                | "RecoilAccuracyMax"
                | "RecoilErrorTime"
                | "RecoilRecoveryRate"
                | "RecoilShakeAmplitude"
                | "MinTimeBetweenRecoilShakes"
                | "IkRecoilDisplacement"
                | "IkRecoilDisplacementScope"
                | "IkRecoilDisplacementScaleBackward"
                | "IkRecoilDisplacementScaleVertical"
        ),
        _ => false,
    }
}
fn aim_group(tag: &str) -> (u8, &'static str) {
    match tag {
        "FirstPersonScopeOffset"
        | "FirstPersonScopeRotationOffset"
        | "FirstPersonScopeAttachmentOffset"
        | "FirstPersonScopeAttachmentRotationOffset" => (0, "Sight alignment"),
        "ReticuleHudPosition"
        | "ReticuleScale"
        | "ReticuleStyleHash"
        | "FirstPersonReticuleStyleHash" => (1, "Reticle"),
        "FirstPersonScopeAttachmentData" => (2, "Scope overrides"),
        tag if tag.contains("Fov") => (3, "Field of view"),
        _ => (4, "Other first-person settings"),
    }
}

fn field_label(field: &str) -> String {
    match field {
        "FirstPersonScopeOffset" => "Sight position".into(),
        "FirstPersonScopeRotationOffset" => "Sight rotation".into(),
        "FirstPersonScopeAttachmentOffset" => "Attached scope position".into(),
        "FirstPersonScopeAttachmentRotationOffset" => "Attached scope rotation".into(),
        "FirstPersonScopeAttachmentFov" => "Attached scope FOV".into(),
        "FirstPersonScopeFov" => "Sight FOV".into(),
        "CameraFov" => "Camera FOV".into(),
        "FirstPersonAimFovMin" => "Min first-person aim FOV".into(),
        "FirstPersonAimFovMax" => "Max first-person aim FOV".into(),
        "ReticuleHudPosition" => "HUD reticle position".into(),
        "Name" => "Game identifier".into(),
        "Model" => "Model name".into(),
        "HumanNameHash" => "Display name label".into(),
        "Audio" => "Sound set".into(),
        "Damage" => "Damage per hit".into(),
        "DamageType" => "Damage type".into(),
        "NetworkPlayerDamageModifier" => "Multiplayer damage to players".into(),
        "NetworkPedDamageModifier" => "Multiplayer damage to NPCs".into(),
        "ForceHitPed" => "Impact force on characters".into(),
        "ClipSize" => "Magazine capacity".into(),
        "TimeBetweenShots" => "Time between shots (seconds)".into(),
        "BulletsInBatch" => "Projectiles per shot".into(),
        "Speed" => "Projectile speed".into(),
        "DamageFallOffRangeMin" => "Damage falloff starts".into(),
        "DamageFallOffRangeMax" => "Damage falloff ends".into(),
        "DamageFallOffModifier" => "Damage multiplier past falloff".into(),
        "HeadShotDamageModifierPlayer" => "Player headshot damage multiplier".into(),
        "HitLimbsDamageModifier" => "Limb damage multiplier".into(),
        "LockOnRange" => "Lock-on range".into(),
        "ReloadTimeMP" => "Multiplayer reload time".into(),
        "ReloadTimeSP" => "Single-player reload time".into(),
        "AnimReloadRate" => "Reload animation speed".into(),
        "AccuracySpread" => "Base spread".into(),
        "BatchSpread" => "Pellet spread".into(),
        "AccurateModeAccuracyModifier" => "Aimed spread multiplier".into(),
        "RunAndGunAccuracyModifier" => "Moving spread multiplier".into(),
        "RunAndGunAccuracyMinOverride" => "Minimum moving spread override".into(),
        "RecoilAccuracyMax" => "Maximum recoil spread".into(),
        "RecoilErrorTime" => "Recoil error time".into(),
        "RecoilRecoveryRate" => "Recoil recovery rate".into(),
        "RecoilShakeAmplitude" => "Camera shake strength".into(),
        "MinTimeBetweenRecoilShakes" => "Minimum time between camera shakes".into(),
        "IkRecoilDisplacement" => "Weapon kick displacement".into(),
        "IkRecoilDisplacementScope" => "Scoped weapon kick displacement".into(),
        "IkRecoilDisplacementScaleBackward" => "Backward kick multiplier".into(),
        "IkRecoilDisplacementScaleVertical" => "Vertical kick multiplier".into(),
        "WeaponRange" => "Maximum range".into(),
        "WeaponAttachBone" => "Attachment bone".into(),
        "ReticuleScale" => "Reticle scale".into(),
        "ReticuleStyleHash" => "Reticle style".into(),
        "FirstPersonReticuleStyleHash" => "First-person reticle style".into(),
        _ => readable_field_name(field),
    }
}

fn readable_field_name(field: &str) -> String {
    let chars: Vec<_> = field.chars().collect();
    let mut label = String::new();
    for (index, &ch) in chars.iter().enumerate() {
        let starts_word = index > 0
            && ch.is_ascii_uppercase()
            && (chars[index - 1].is_ascii_lowercase()
                || chars.get(index + 1).is_some_and(char::is_ascii_lowercase));
        if starts_word {
            label.push(' ');
        }
        if index > 0 && (starts_word && chars.get(index + 1).is_some_and(char::is_ascii_lowercase))
        {
            label.push(ch.to_ascii_lowercase());
        } else {
            label.push(ch);
        }
    }
    label.replace("Fov", "FOV").replace("fov", "FOV")
}
fn ballistics_group(tag: &str) -> (u8, &'static str) {
    if tag.contains("FallOff") || tag.contains("Range") {
        (2, "RANGE & FALLOFF")
    } else if tag.contains("Damage") {
        (0, "DAMAGE")
    } else {
        (1, "FIRING & RELOAD")
    }
}

fn field_unit(field: &str) -> Option<&'static str> {
    match field {
        "WeaponRange" | "LockOnRange" | "DamageFallOffRangeMin" | "DamageFallOffRangeMax" => {
            Some("m")
        }
        "Speed" => Some("m/s"),
        "TimeBetweenShots" | "ReloadTimeMP" | "ReloadTimeSP" | "RecoilErrorTime" => Some("s"),
        "DamageFallOffModifier"
        | "HeadShotDamageModifierPlayer"
        | "HitLimbsDamageModifier"
        | "AnimReloadRate"
        | "AccurateModeAccuracyModifier"
        | "RunAndGunAccuracyModifier"
        | "IkRecoilDisplacementScaleBackward"
        | "IkRecoilDisplacementScaleVertical" => Some("×"),
        "CameraFov"
        | "FirstPersonAimFovMin"
        | "FirstPersonAimFovMax"
        | "FirstPersonScopeFov"
        | "FirstPersonScopeAttachmentFov" => Some("°"),
        _ => None,
    }
}
fn display_number(value: &str) -> String {
    let Ok(number) = value.parse::<f64>() else {
        return value.into();
    };
    if !number.is_finite() || !value.contains('.') {
        return value.into();
    }
    let rounded = format!("{number:.5}");
    if rounded
        .parse::<f64>()
        .is_ok_and(|shown| shown == 0. && number != 0.)
    {
        return value.into();
    }
    rounded.trim_end_matches('0').trim_end_matches('.').into()
}

fn sidebar_scrollbar(rows: usize, handle: UniformListScrollHandle) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let content = px(rows as f32 * 34.);
            let viewport = bounds.size.height;
            if viewport <= px(0.) || content <= viewport {
                return;
            }
            let thumb = (viewport * (viewport / content)).max(px(20.)).min(viewport);
            let offset = -handle.0.borrow().base_handle.offset().y;
            let fraction = (offset / (content - viewport)).clamp(0., 1.);
            let origin = bounds.origin + point(px(0.), (viewport - thumb) * fraction);
            window.paint_quad(fill(bounds, rgb(theme_color(HAIRLINE))));
            window.paint_quad(fill(
                Bounds {
                    origin,
                    size: size(px(3.), thumb),
                },
                rgb(0x71717a),
            ));
        },
    )
    .absolute()
    .right(px(3.))
    .top_0()
    .bottom_2()
    .w(px(3.))
}
fn weapon_count(count: usize) -> String {
    format!("{count} {}", if count == 1 { "weapon" } else { "weapons" })
}

fn display_path(path: &std::path::Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
}
fn modified_label(time: SystemTime) -> String {
    let seconds = SystemTime::now()
        .duration_since(time)
        .unwrap_or_default()
        .as_secs();
    if seconds < 60 {
        "Modified just now".into()
    } else if seconds < 3600 {
        format!("Modified {} min ago", seconds / 60)
    } else if seconds < 86400 {
        format!("Modified {} hr ago", seconds / 3600)
    } else {
        format!("Modified {} days ago", seconds / 86400)
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        PALETTE.with(|cell| cell.set((self.preferences.theme, self.preferences.accent)));
        let drawer = self.drawer.clone();
        self.update_preview(drawer.as_ref());
        let export_open = matches!(
            self.menu,
            Some(Menu::Export | Menu::ExportFinished | Menu::ExportGuide)
        );
        let body = if self.settings_open {
            self.settings_page(cx).into_any_element()
        } else if let Some((_, project)) = &self.project {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .child(self.sidebar(project, &self.files, cx))
                .child(self.builder_workspace(window.viewport_size().width >= px(1290.), cx))
                .when(self.weapon_draft.is_none(), |layout| {
                    layout.child(self.inspection_panel(drawer.as_ref(), cx))
                })
                .into_any_element()
        } else {
            self.welcome(cx).into_any_element()
        };
        let mut view = div()
            .id("workspace")
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.stat_drag.is_some() {
                    this.update_stat_drag(event.position.x);
                    cx.notify();
                    return;
                }
                if let Some(scrub) = &mut this.scrub {
                    let steps = (f32::from(event.position.x - scrub.origin) / 6.).trunc() as f64;
                    if steps != 0. || scrub.moved {
                        if let Some((_, _, value)) = &mut this.edit {
                            let number = scrub.initial + steps * scrub.step;
                            *value = format!("{number:.precision$}", precision = scrub.decimals);
                            scrub.moved = true;
                            this.preview = None;
                            cx.notify();
                        }
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.stat_drag.take().is_some() {
                        let result = this.apply();
                        this.report(result, cx);
                        return;
                    }
                    if let Some(scrub) = this.scrub.take() {
                        if scrub.moved {
                            let result = this.apply();
                            this.report(result, cx);
                        } else {
                            this.edit = None;
                            cx.notify();
                        }
                    }
                }),
            )
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let result = this.dropped(paths);
                this.report(result, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme_color(CANVAS)))
            .text_color(rgb(theme_color(FG)))
            .text_size(px(13.))
            .font_family(UI_FONT)
            .child(self.toolbar(window, cx))
            .child(body);
        let mut status = div()
            .h(px(24.))
            .px_3()
            .flex_shrink_0()
            .flex()
            .gap_4()
            .items_center()
            .bg(rgb(theme_color(CHROME)))
            .when(self.project.is_some(), |chrome| {
                chrome.border_t_1().border_color(rgb(theme_color(LINE)))
            })
            .text_size(px(11.))
            .text_color(rgb(theme_color(MUTED)));
        if let Some((path, project)) = &self.project {
            status = status
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(display_path(path)),
                )
                .child(div().truncate().child(if self.edit.is_some() {
                    format!(
                        "{} · Enter apply · Esc cancel · {SHORTCUT_KEY}+A clear",
                        self.status
                    )
                } else {
                    self.status.clone()
                }))
                .child(if self.diagnostics.is_empty() {
                    div()
                        .flex_shrink_0()
                        .text_color(rgb(0x9fdda7))
                        .child("✓ Valid")
                        .into_any_element()
                } else {
                    let count = self.diagnostics.len();
                    let preview: Vec<_> = self.diagnostics.iter().take(3).cloned().collect();
                    control(
                        "status-issues",
                        format!(
                            "▲ {count} {}",
                            match (self.files.is_empty(), count) {
                                (true, 1) => "issue",
                                (true, _) => "issues",
                                (false, 1) => "warning",
                                (false, _) => "warnings",
                            }
                        ),
                    )
                    .h(px(19.))
                    .rounded_full()
                    .bg(rgb(0x382816))
                    .text_color(rgb(0xffcd87))
                    .tooltip(move |_, cx| {
                        cx.new(|_| IssueTooltip(preview.clone(), count - preview.len()))
                            .into()
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = None;
                        this.show(Drawer::Validation);
                        cx.notify();
                    }))
                    .into_any_element()
                })
                .child(weapon_count(project.weapons.len()))
                .child(format!("{SHORTCUT_KEY}+S Save   {SHORTCUT_KEY}+E Export"));
        } else {
            status = status.child(self.status.clone());
        }
        view = view.child(status);
        if export_open {
            view = view.child(self.export_dialog(window, cx));
        } else if self.project.is_some() {
            if let Some(panel) = self.menu_panel(cx) {
                view =
                    view.child(div().id("dismiss-menu").absolute().inset_0().on_click(
                        cx.listener(|this, _, _, cx| {
                            this.menu = None;
                            this.texture_reduction_edit = false;
                            cx.notify();
                        }),
                    ))
                    .child(
                        panel
                            .absolute()
                            .top(px(43.))
                            .w(px(208.))
                            .p_1()
                            .rounded_lg()
                            .bg(rgb(theme_color(SIDEBAR)))
                            .border_1()
                            .border_color(rgb(theme_color(LINE)))
                            .when(self.menu == Some(Menu::YtdConfirmation), |panel| {
                                panel.right(px(12.)).w(px(360.)).p_4().rounded_lg()
                            })
                            .when(self.menu == Some(Menu::Resources), |panel| {
                                panel.left(px(230.)).w(px(520.))
                            })
                            .when(self.menu == Some(Menu::Import), |panel| {
                                panel.left(px(230.))
                            })
                            .when(self.menu == Some(Menu::Preview), |panel| {
                                panel.left(px(if cfg!(windows) { 194. } else { 70. }))
                            })
                            .when(self.menu == Some(Menu::File), |panel| {
                                panel.left(px(if cfg!(windows) { 132. } else { 8. }))
                            })
                            .when(self.menu == Some(Menu::Edit), |panel| {
                                panel.left(px(if cfg!(windows) { 132. } else { 8. }))
                            })
                            .when(self.menu == Some(Menu::Help), |panel| {
                                panel.left(px(if cfg!(windows) { 132. } else { 8. }))
                            }),
                    );
            }
        }
        if !export_open && let Some(position) = self.entry_menu {
            view = view.child(self.entry_context_menu(position, cx));
        }
        view
    }
}
