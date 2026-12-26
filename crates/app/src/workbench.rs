#[path = "export_dialog.rs"]
mod export_dialog;
#[path = "properties.rs"]
mod properties;
#[path = "sidebar.rs"]
mod sidebar;
#[path = "toolbar.rs"]
mod toolbar;
use super::*;
use gpui::prelude::FluentBuilder;
use std::time::SystemTime;
#[path = "builder_ui.rs"]
mod builder_ui;
#[path = "input.rs"]
pub(crate) mod input;
pub(super) use builder_ui::StatDrag;
use input::Target;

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
    sections: [Option<Properties>; 7],
}

#[derive(Default)]
pub(super) struct RenderCache {
    preset: std::cell::RefCell<Option<properties::Preset>>,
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
    Changes(SharedString),
    SelectedXml,
    File(String),
    Validation,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Section {
    General,
    Ballistics,
    Ammo,
    Recoil,
    Effects,
    Aim,
    Attachments,
}

impl Section {
    pub(super) fn defaults() -> std::collections::HashSet<Self> {
        [Self::General, Self::Ballistics].into_iter().collect()
    }

    fn of(tag: &str) -> Self {
        if ammo_field(tag) {
            Self::Ammo
        } else if matches!(tag, "RecoilShakeHash" | "RecoilShakeHashFirstPerson") {
            Self::Effects
        } else if tag.starts_with("FirstPerson")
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

#[path = "tools.rs"]
mod tools;
pub(super) use tools::Tools;
type Command = fn(&mut Editor) -> Result<()>;

fn control(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    bare_control(id, label).hover(|style| style.bg(rgb(theme_color(HOVER))))
}

fn action_icon(label: &str) -> Option<&'static str> {
    match label {
        "Save" | "● Save" | "Save project" => Some("save"),
        "↗ Asset folder" | "Open project…" | "FiveM resource folder" => Some("folder"),
        "New project" | "＋ Metadata" | "＋ Assets" | "Add Weapon" => Some("add"),
        "Open in CodeWalker" => Some("mesh"),
        "View Generated XML" | "fxmanifest.lua" => Some("code"),
        _ => None,
    }
}
fn icon(name: &'static str) -> Svg {
    svg()
        .path(name)
        .size(px(14.))
        .flex_shrink_0()
        .text_color(rgb(theme_color(MUTED)))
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
    child: impl IntoElement,
    width: f32,
    unit: Option<&'static str>,
) -> Stateful<Div> {
    div()
        .id(("value", index))
        .bg(rgb(theme_color(INPUT)))
        .border_1()
        .rounded_md()
        .h(px(36.))
        .px_2()
        .flex()
        .items_center()
        .w(px(width))
        .hover(|style| style.border_color(rgb(theme_color(FOCUS))))
        .child(child)
        .when_some(unit, |field, unit| {
            field.gap_1().child(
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
                            .items_center()
                            .when_some(recent.thumbnail.clone(), |d, thumb| {
                                d.child(img(thumb).size(px(38.)).rounded_md().mr_2())
                            })
                            .child(div().flex_1().truncate().child(name))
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
                            this.before_switch()
                                .map(|()| this.queue_open(folder.clone()))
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
                "Open a Studio.vws launcher or project.json.",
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
                            this.dialogs.menu = if this.dialogs.menu == Some(Menu::Import) {
                                None
                            } else {
                                Some(Menu::Import)
                            };
                            cx.notify();
                        }
                    })),
            );
        }
        if matches!(self.dialogs.menu, Some(Menu::Import | Menu::Resources))
            && let Some(panel) = self.menu_panel(cx)
        {
            start = start.child(panel.px_4().py_2().bg(rgb(theme_color(CHROME))));
        }
        div().id("welcome").flex_1().min_h_0().overflow_y_scroll()
            .child(div().mx_auto().max_w(px(980.)).px_8().py_12()
                .child(page_title("Weapon packs"))
                .child(div().mt_6().flex().gap_4().child(start).child(recents))
                .child(div().mt_4().text_size(px(12.)).text_color(rgb(theme_color(MUTED))).child("Drop a project, resource folder, or replacement .meta anywhere in this window.")))
    }

    fn selected_xml(&self) -> Option<String> {
        let entry = self.entry()?;
        let Some(session) = self.input.as_ref().filter(|s| s.changed_field()) else {
            return entry.xml().ok();
        };
        let (path, attribute) = session.field()?;
        let Ok(value) = session.stored_value() else {
            return entry.xml().ok();
        };
        let mut draft = entry.clone();
        let mut node = &mut draft;
        for &index in path {
            node = node.children.get_mut(index)?;
        }
        if let Some(attribute) = attribute {
            node.attributes.get_mut(attribute)?.1 = value.into_owned();
        } else {
            node.text = value.into_owned();
        }
        draft.xml().ok()
    }
    fn update_preview(&mut self, drawer: Option<&Drawer>) {
        if self.preview.as_ref().map(|(cached, ..)| cached) == drawer {
            return;
        }
        self.preview = None;
        let Some(drawer) = drawer else { return };
        let text = match drawer {
            Drawer::Changes(text) => text.to_string(),
            Drawer::SelectedXml => self
                .selected_xml()
                .unwrap_or_else(|| "Select an entry to preview its XML.".into()),
            Drawer::File(name) => self
                .files
                .get(name)
                .cloned()
                .unwrap_or_else(|| "Output is unavailable. Check validation.".into()),
            Drawer::Validation => return,
        };
        let lines: Vec<_> = text.lines().map(PreviewLine::new).collect();
        let widest = lines
            .iter()
            .enumerate()
            .max_by_key(|(_, line)| line.source.len())
            .map_or(0, |(index, _)| index);
        self.preview = Some((drawer.clone(), std::sync::Arc::new(lines), widest));
    }
    pub(super) fn navigate_issue(&mut self, text: &str) -> Result<()> {
        self.commit_input()?;
        let (_, project) = self.project.as_ref().context("Open a project first")?;
        let target = issue_target(project, text);
        self.status = text.to_owned();
        if let Some((component, id, field)) = target {
            self.selection.components = component;
            self.selection.selected = id;
            self.selection.selected_entries.clear();
            self.advanced = true;
            self.open_sections.insert(Section::General);
            self.dialogs.drawer = None;
            self.close_assets();
            self.preview = None;
            self.selection.weapon_filter.clear();
            if let Some(node) = self.entry()
                && let Some((i, child)) = node
                    .children
                    .iter()
                    .enumerate()
                    .find(|(_, c)| c.tag == field)
            {
                self.begin_input(Target::Property(vec![i], None), child.text.clone());
            }
        } else if let Some(asset) = match issue_asset(text) {
            Some(name) => project.assets.get(name),
            None => project
                .assets
                .iter()
                .filter(|a| text.contains(*a))
                .max_by_key(|n| n.len()),
        } {
            self.selection.weapon_filter = asset.clone();
            self.dialogs.drawer = None;
        }
        Ok(())
    }

    fn validation_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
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
        for (index, issue) in self.diagnostics.iter().enumerate() {
            let text = issue.clone();
            panel = panel.child(
                div()
                    .id(("issue", index))
                    .cursor_pointer()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(theme_color(LINE)))
                    .hover(|style| style.bg(rgb(theme_color(HOVER))))
                    .child(issue.clone())
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        let result = editor.navigate_issue(&text);
                        editor.report(result, cx);
                    })),
            );
        }
        panel
    }
    fn drawer(&self, drawer: &Drawer, cx: &mut Context<Self>) -> Div {
        let title = match drawer {
            Drawer::Changes(_) => "Project report",
            Drawer::SelectedXml => "Selected XML",
            Drawer::File(name) => name,
            Drawer::Validation => "Validation",
        }
        .to_owned();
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
                    .min_h(px(38.))
                    .px_2()
                    .flex()
                    .flex_wrap()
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
                                .child(control("preview-lua", "Manifest").when(matches!(drawer, Drawer::File(name) if name == "fxmanifest.lua"), |tab| tab.bg(rgb(theme_color(HOVER))).text_color(rgb(theme_color(ACCENT)))).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.dialogs.drawer = Some(Drawer::File("fxmanifest.lua".into()));
                                        cx.notify();
                                    },
                                )))
                                .child(bare_control("copy-preview", "").gap_2().child(icon("copy")).child("Copy").hover(|button| button.bg(rgb(theme_color(HOVER)))).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some((_, lines, _)) = &this.preview {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                lines.iter().map(|line|line.source.as_str()).collect::<Vec<_>>().join("\n"),
                                            ));
                                            this.status = "Preview copied".into();
                                            cx.notify();
                                        }
                                    },
                                ))),
                        )
                    })
                    .child(control("close-drawer", "×").on_click(cx.listener(|this, _, _, cx| {
                        this.dialogs.drawer = None;
                        cx.notify();
                    }))),            )
            .child(if matches!(drawer, Drawer::Validation) {
                self.validation_panel(cx).into_any_element()
            } else {
                let (lines, widest) = self.preview.as_ref()
                    .map(|(_, lines, widest)| (lines.clone(), *widest))
                    .unwrap_or_default();
                uniform_list("drawer-scroll", lines.len(), move |range, _, _| {
                    range
                        .map(|index| {
                            let line = &lines[index].source;
                            let color = if line.trim_start().starts_with('<')
                                || line.contains(" → ") || line.starts_with("Duplicate ·") || line.starts_with("Missing ·") || line.trim_start().starts_with("data_file")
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
                                .child(div().text_color(preview_color(color)).child(lines[index].styled()))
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

fn invalidate_drag_preview(
    preview: &mut Option<(Drawer, std::sync::Arc<Vec<PreviewLine>>, usize)>,
) {
    preview.take_if(|(drawer, ..)| matches!(drawer, Drawer::SelectedXml));
}

const PREVIEW_STRING: u32 = 0xb3d89d;

fn preview_color(base: u32) -> Hsla {
    let mut color = Hsla::from(rgb(theme_color(base)));
    if PALETTE.with(|cell| cell.get().0 == preferences::Theme::Light) {
        // Keep the selected hue legible on the white drawer background.
        color.l = color.l.min(0.28);
    }
    color
}

pub(super) struct PreviewLine {
    source: String,
    styled: std::sync::OnceLock<(SharedString, Vec<std::ops::Range<usize>>)>,
}
impl PreviewLine {
    fn new(line: &str) -> Self {
        Self {
            source: line.to_owned(),
            styled: Default::default(),
        }
    }
    fn styled(&self) -> StyledText {
        let (text, spans) = self.styled.get_or_init(|| {
            let text = self.source.replace(' ', "\u{00a0}");
            let mut spans = Vec::new();
            let mut open = None;
            for (index, ch) in text.char_indices() {
                match open {
                    Some((quote, start)) if ch == quote => {
                        spans.push(start..index + 1);
                        open = None;
                    }
                    None if matches!(ch, '\'' | '"') => open = Some((ch, index)),
                    _ => {}
                }
            }

            (text.into(), spans)
        });
        let color = preview_color(PREVIEW_STRING);
        StyledText::new(text.clone()).with_highlights(spans.iter().cloned().map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(color),
                    ..Default::default()
                },
            )
        }))
    }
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
    ("AUDIO_ITEM_COMPACT_RIFLE", "Compact Rifle"),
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

fn field_choices(tag: &str, value: &str) -> std::borrow::Cow<'static, [&'static str]> {
    use std::borrow::Cow;
    if tag == "Audio" {
        return Cow::Owned(SOUND_SETS.iter().map(|(sound, _)| *sound).collect());
    }
    if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false") {
        return Cow::Borrowed(&["true", "false"]);
    }
    let choices: &'static [&'static str] = match tag {
        "DamageType" => &["BULLET", "MELEE", "EXPLOSIVE", "FIRE", "ELECTRIC", "NONE"],
        "WeaponAttachBone" => &[
            "WAPClip",
            "WAPBarrel",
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
        Cow::Borrowed(choices)
    } else {
        Cow::Borrowed(&[])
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
        Archetype::Utility => "build",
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
        "GROUP_PETROLCAN"
        | "GROUP_FIREEXTINGUISHER"
        | "GROUP_DIGISCANNER"
        | "GROUP_HACKINGDEVICE"
        | "GROUP_METALDETECTOR" => Archetype::Utility,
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
        Section::General => matches!(tag, "Name" | "Model" | "HumanNameHash"),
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
            "DamageType"
                | "NetworkPlayerDamageModifier"
                | "NetworkPedDamageModifier"
                | "ForceHitPed"
                | "Speed"
                | "LockOnRange"
                | "DamageFallOffRangeMin"
                | "DamageFallOffRangeMax"
                | "DamageFallOffModifier"
                | "HeadShotDamageModifierPlayer"
                | "HitLimbsDamageModifier"
        ),
        Section::Recoil => matches!(
            tag,
            "AccuracySpread"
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
        "FirstPersonAimFovMin" => "Min first-person aim FOV".into(),
        "FirstPersonAimFovMax" => "Max first-person aim FOV".into(),
        "ReticuleHudPosition" => "HUD reticle position".into(),
        "Name" => "Game identifier".into(),
        "Model" => "Model name".into(),
        "HumanNameHash" => "Display name label".into(),
        "Audio" => "Sound set".into(),
        "Damage" => "Damage per hit".into(),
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
        if starts_word && chars.get(index + 1).is_some_and(char::is_ascii_lowercase) {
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

fn display_size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.1} KiB", bytes as f64 / 1024.),
        1_048_576..=1_073_741_823 => format!("{:.2} MiB", bytes as f64 / 1_048_576.),
        _ => format!("{:.2} GiB", bytes as f64 / 1_073_741_824.),
    }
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
    } else if seconds < 2 * 86400 {
        "Modified 1 day ago".into()
    } else {
        format!("Modified {} days ago", seconds / 86400)
    }
}

pub(super) struct Panes {
    #[cfg(all(test, windows))]
    pub inspector_toggle: std::rc::Rc<std::cell::Cell<Option<Point<Pixels>>>>,
    preferred: [f32; 2],
    pub width: [f32; 2],
    hidden: [bool; 2],
    drag: Option<(usize, Pixels, f32)>,
    priority: usize,
}
impl Default for Panes {
    fn default() -> Self {
        Self {
            #[cfg(all(test, windows))]
            inspector_toggle: Default::default(),
            preferred: [244., 320.],
            width: [244., 320.],
            hidden: [false; 2],
            drag: None,
            priority: 0,
        }
    }
}
impl Panes {
    pub(super) fn load(p: &Preferences) -> Self {
        Self {
            preferred: p.pane_widths.map(|w| w.clamp(160., 1600.)),
            hidden: p.pane_hidden,
            ..Self::default()
        }
    }

    pub(super) fn reveal(&mut self, side: usize) {
        self.hidden[side] = false;
        self.priority = side;
    }
    fn toggle(&mut self, side: usize) {
        self.hidden[side] = self.width[side] > 0.;
        self.priority = if self.hidden[side] { 1 - side } else { side };
        self.drag = None;
    }
    fn layout(&mut self, viewport: f32, draft: bool) {
        let both = !draft && !self.hidden.contains(&true) && viewport >= 460. + 476. + 12.;
        let chrome = if draft {
            6.
        } else if both {
            12.
        } else {
            24.
        };
        let mut remaining = (viewport - 460. - chrome).max(0.);
        self.width = [0.; 2];
        for side in [self.priority, 1 - self.priority] {
            let min = [196., 280.][side];
            if self.hidden[side] || (draft && side == 1) || remaining < min {
                continue;
            }
            let reserve =
                if side == self.priority && !self.hidden[1 - side] && !draft && remaining >= 476. {
                    [280., 196.][side]
                } else {
                    0.
                };
            self.width[side] = self.preferred[side].min(remaining - reserve);
            remaining -= self.width[side];
        }
    }
}
impl Editor {
    fn update_scrub(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let (Some(scrub), Some(session)) = (&mut self.scrub, &mut self.input) else {
            return;
        };
        let steps = (f32::from(x - scrub.origin) / 6.).trunc() as f64;
        if steps == 0. && !scrub.moved {
            return;
        }
        let number = scrub.initial + steps * scrub.step;
        let next = format!("{number:.precision$}", precision = scrub.decimals);
        if session.text() != next && number.is_finite() {
            session.set_value(next);
            scrub.moved = true;
            invalidate_drag_preview(&mut self.preview);
            cx.notify();
        }
    }

    pub(super) fn finish_numeric_drag(&mut self, x: Option<Pixels>, cx: &mut Context<Self>) {
        if self.stat_drag.is_some() {
            self.finish_stat_drag(x, cx);
            return;
        }
        if let Some(x) = x {
            self.update_scrub(x, cx);
        }
        if let Some(scrub) = self.scrub.take() {
            if scrub.moved {
                let result = self.commit_input();
                self.report(result, cx);
            } else {
                if x.is_none() {
                    self.input = None;
                }
                cx.notify();
            }
        }
    }

    fn split_width(&self, side: usize) -> f32 {
        if self.panes.width[side] > 0. { 6. } else { 18. }
    }
    fn pane_handle(&self, side: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.panes.width[side] > 0.;
        div()
            .id(("split", side))
            .w(px(18.))
            .absolute()
            .top_0()
            .bottom_0()
            .when(side == 0, |d| {
                d.left(px((self.panes.width[side] - 6.).max(0.)))
            })
            .when(side == 1, |d| {
                d.right(px((self.panes.width[side] - 6.).max(0.)))
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(7.))
                    .w(px(4.))
                    .bg(rgb(theme_color(LINE))),
            )
            .when(open, |d| {
                d.cursor_col_resize()
                    .tooltip(|_, cx| {
                        cx.new(|_| {
                            FullValueTooltip("Drag to resize · Double-click to reset width".into())
                        })
                        .into()
                    })
                    .hover(|d| d.bg(rgb(theme_color(LINE))))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.panes.priority = side;
                            if event.click_count == 2 {
                                this.panes.preferred[side] = Panes::default().preferred[side];
                                this.persist_layout(cx);
                                this.panes.drag = None;
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            }
                            this.panes.drag =
                                Some((side, event.position.x, this.panes.width[side]));
                            cx.stop_propagation();
                        }),
                    )
            })
            .child(
                div().absolute().top(relative(0.45)).left_0().child(
                    bare_control(
                        ("toggle-pane", side),
                        if open == (side == 0) { "‹" } else { "›" },
                    )
                    .w(px(18.))
                    .px_0()
                    .justify_center()
                    .h(px(44.))
                    .relative()
                    .map(|button| {
                        #[cfg(all(test, windows))]
                        if side == 1 {
                            let position = self.panes.inspector_toggle.clone();
                            return button.child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, _, _, _| position.set(Some(bounds.center())),
                                )
                                .absolute()
                                .inset_0()
                                .size_full(),
                            );
                        }
                        button
                    })
                    .text_size(px(18.))
                    .tooltip(move |_, cx| {
                        let verb = if open { "Hide" } else { "Show" };
                        let name = if side == 0 {
                            "project sidebar"
                        } else {
                            "inspector"
                        };
                        cx.new(|_| FullValueTooltip(format!("{verb} {name}")))
                            .into()
                    })
                    .bg(rgb(theme_color(INPUT)))
                    .hover(|d| d.bg(rgb(theme_color(HOVER))))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.panes.toggle(side);
                            this.persist_layout(cx);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
                ),
            )
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.flush_preferences(cx);
        self.navigation.clear();
        if !self.dialogs.settings_open {
            self.detected_paths = None;
        }
        PALETTE.with(|cell| cell.set((self.preferences.theme, self.preferences.accent)));
        let drawer = self.dialogs.drawer.clone();
        self.update_preview(drawer.as_ref());
        let export_open = matches!(
            self.dialogs.menu,
            Some(Menu::Export | Menu::ExportFinished | Menu::ExportGuide)
        );
        let viewport = f32::from(window.viewport_size().width);
        self.panes.layout(viewport, self.weapon_draft.is_some());
        self.sync_viewer(window, cx);
        let body = if self.dialogs.settings_open {
            self.settings_page(cx).into_any_element()
        } else if let Some(crate::visual::Visual::Compare(v)) = &self.visual {
            self.resize_panel(v, window.viewport_size().width >= px(680.), cx)
                .into_any_element()
        } else if let Some(crate::visual::Visual::Model(v)) = &self.visual
            && v.expanded
        {
            self.model_panel(v, cx).into_any_element()
        } else if let Some((_, project)) = &self.project {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .when(self.panes.width[0] > 0., |d| {
                    d.child(self.sidebar(project, &self.files, cx))
                })
                .child(div().w(px(self.split_width(0))).flex_shrink_0())
                .child(self.builder_workspace(
                    viewport
                        - self.panes.width.iter().sum::<f32>()
                        - self.split_width(0)
                        - self.split_width(1)
                        >= 760.,
                    cx,
                ))
                .when(self.weapon_draft.is_none(), |layout| {
                    layout
                        .child(div().w(px(self.split_width(1))).flex_shrink_0())
                        .when(self.panes.width[1] > 0., |d| {
                            d.child(self.inspection_panel(drawer.as_ref(), cx))
                        })
                })
                .child(self.pane_handle(0, cx))
                .when(self.weapon_draft.is_none(), |d| {
                    d.child(self.pane_handle(1, cx))
                })
                .into_any_element()
        } else {
            self.welcome(cx).into_any_element()
        };
        let mut view = div()
            .id("workspace")
            .relative()
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if this.input.as_ref().is_some_and(|s| {
                    !matches!(s.target, Target::Choice(..)) && !s.contains(event.position)
                }) {
                    let result = this.commit_input();
                    if result.is_err() {
                        cx.stop_propagation();
                    }
                    this.report(result, cx);
                }
            }))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.textures.limit_drag.is_some() {
                    if event.pressed_button == Some(MouseButton::Left)
                        && this.dialogs.menu == Some(Menu::YtdConfirmation)
                    {
                        this.slide_limit(event.position.x, cx);
                        return;
                    }
                    this.textures.limit_drag = None;
                }
                if let Some(s) = &mut this.input
                    && s.dragging
                {
                    if event.pressed_button == Some(MouseButton::Left) {
                        s.drag(event.position.x);
                        cx.notify();
                        return;
                    }
                    s.dragging = false;
                }
                if let Some((side, start, width)) = this.panes.drag {
                    if event.pressed_button == Some(MouseButton::Left) {
                        let delta =
                            f32::from(event.position.x - start) * if side == 0 { 1. } else { -1. };
                        this.panes.preferred[side] =
                            (width + delta).clamp([196., 280.][side], 620.);
                        cx.notify();
                        return;
                    }
                    this.panes.drag = None;
                    this.persist_layout(cx);
                }
                if let Some(crate::visual::Visual::Compare(v)) = &mut this.visual {
                    if event.pressed_button != Some(MouseButton::Left) {
                        v.drag = None;
                    }
                    this.slide_resize(event.position.x, cx);
                    return;
                }
                if event.pressed_button == Some(MouseButton::Left) {
                    if this.stat_drag.is_some() {
                        this.update_stat_drag(event.position.x, cx);
                    } else if this.scrub.is_some() {
                        this.update_scrub(event.position.x, cx);
                    }
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.textures.limit_drag = None;
                    this.finish_numeric_drag(Some(event.position.x), cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.textures.limit_drag = None;
                    if let Some(crate::visual::Visual::Compare(v)) = &mut this.visual {
                        v.drag = None;
                    }
                    if let Some(s) = &mut this.input {
                        s.dragging = false;
                    }
                    if this.panes.drag.take().is_some() {
                        this.persist_layout(cx);
                    }
                    this.finish_numeric_drag(Some(event.position.x), cx);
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
            .children(self.tools_view(cx))
            .when_some(self.updates.version(), |view, version| {
                view.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .gap_3()
                        .px_3()
                        .py_1()
                        .bg(rgb(theme_color(SIDEBAR)))
                        .child(format!(
                            "vWeapons Studio {version} available · Installed {}",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .when(!self.updates.running, |bar| {
                            bar.child(
                                control("update-now", "Update now")
                                    .on_click(cx.listener(|this, _, _, cx| this.update_now(cx))),
                            )
                        })
                        .when(
                            self.updates.running
                                || self.updates.message.starts_with("Update failed"),
                            |bar| bar.child(self.updates.message.clone()),
                        ),
                )
            })
            .child(body);
        let mut status = div()
            .h(px(30.))
            .px_3()
            .flex_shrink_0()
            .flex()
            .gap_3()
            .items_center()
            .bg(rgb(theme_color(CHROME)))
            .border_t_1()
            .border_color(rgb(theme_color(LINE)))
            .text_size(px(12.))
            .text_color(rgb(theme_color(MUTED)));
        if let Some((path, project)) = &self.project {
            let full_status = self.status.clone();
            status = status
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .id("status-message")
                        .tooltip(move |_, cx| {
                            cx.new(|_| FullValueTooltip(full_status.clone())).into()
                        })
                        .child(self.status.clone()),
                )
                .when(viewport >= 1200. && self.input.is_none(), |d| {
                    d.child(
                        div()
                            .max_w(px(viewport * 0.3))
                            .truncate()
                            .child(display_path(path)),
                    )
                })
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
                        this.dialogs.menu = None;
                        this.show(Drawer::Validation);
                        cx.notify();
                    }))
                    .into_any_element()
                })
                .when_some(self.progress.clone(), |bar, p| {
                    let (i, n) = p.counts();
                    bar.child(
                        control("cancel-build", format!("Cancel {i}/{n}"))
                            .on_click(move |_, _, _| p.cancel()),
                    )
                })
                .when(self.selection.selected_entries.len() > 1, |bar| {
                    bar.child(format!(
                        "Editing {} selected",
                        self.selection.selected_entries.len()
                    ))
                })
                .when(self.input.is_some(), |bar| {
                    bar.child("Enter to apply · Esc to cancel")
                })
                .when(
                    self.input.is_none() && self.selection.selected_entries.len() <= 1,
                    |bar| bar.child(weapon_count(project.weapons.len())),
                );
        } else {
            status = status.child(self.status.clone());
        }
        view = view
            .when(self.tools.tasks, |d| d.child(self.task_panel(cx)))
            .child(status.child(
                control("show-tasks", if self.busy { "Tasks •" } else { "Tasks" }).on_click(
                    cx.listener(|e, _, _, cx| {
                        e.tools.tasks = !e.tools.tasks;
                        cx.notify();
                    }),
                ),
            ));
        if export_open {
            view = view.child(self.export_dialog(window, cx));
        } else if self.project.is_some() && self.dialogs.menu.is_some() {
            view = view.child(
                div()
                    .id("dismiss-menu")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dialogs.menu = None;
                        cx.notify();
                    })),
            );
        }
        if !export_open && let Some(position) = self.dialogs.entry_menu {
            view = view.child(self.entry_context_menu(position, cx));
        }
        if self.error_notice.is_some() && self.error_timer.is_none() {
            self.error_timer = Some(cx.spawn(async |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.dismiss_error();
                    cx.notify();
                });
            }));
        }
        view.when_some(self.error_notice.clone(), |view, msg| {
            let invalid = self
                .input
                .as_ref()
                .is_some_and(|s| s.error.as_ref() == Some(&msg));
            view.child(
                div()
                    .absolute()
                    .right(px(16.))
                    .bottom(px(36.))
                    .w(px(420.))
                    .p_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0xf87171))
                    .bg(rgb(0x521d22))
                    .text_color(rgb(0xffeeee))
                    .text_size(px(14.))
                    .child(div().flex_1().min_w_0().child(msg))
                    .when(invalid, |d| d.child("Esc to cancel"))
                    .child(
                        bare_control("dismiss-error", "×")
                            .flex_shrink_0()
                            .tooltip(|_, cx| {
                                cx.new(|_| FullValueTooltip("Dismiss error".into())).into()
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.error_timer = None;
                                this.dismiss_error();
                                cx.notify();
                            })),
                    ),
            )
        })
    }
}

pub(crate) fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let n = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(n.len())
        .any(|w| w.eq_ignore_ascii_case(n))
}

fn node_matches(n: &Node, q: &str) -> bool {
    let has = |s: &str| contains_ascii_ignore_case(s, q);
    has(&n.tag)
        || has(&n.text)
        || n.attributes.iter().any(|(k, v)| has(k) || has(v))
        || n.children.iter().any(|c| node_matches(c, q))
}

fn issue_asset(text: &str) -> Option<&str> {
    text.strip_prefix("Missing asset ")
        .or_else(|| missing_texture_model(text))
        .or_else(|| {
            text.strip_prefix("Could not check embedded textures in ")?
                .split_once(": ")
                .map(|(asset, _)| asset)
        })
}

fn issue_target(project: &WeaponPackProject, text: &str) -> Option<(bool, usize, &'static str)> {
    if let Some(asset) = issue_asset(text) {
        return project
            .weapons
            .iter()
            .position(|entry| entry.assets.iter().any(|name| name == asset))
            .map(|id| (false, id, "Model"))
            .or_else(|| {
                project
                    .components
                    .iter()
                    .position(|entry| entry.assets.iter().any(|name| name == asset))
                    .map(|id| (true, id, "Model"))
            });
    }
    let named = |node: &Node| {
        let name = node.field("Name");
        (!name.is_empty()
            && text
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|part| part == name))
            || (name.is_empty() && text.starts_with("Missing") && text.contains("name"))
    };
    if (text.contains("attachment") || text.contains("component"))
        && let Some(id) = project
            .components
            .iter()
            .position(|entry| named(&entry.info))
    {
        return Some((
            true,
            id,
            if text.contains("mounting point") {
                "WeaponAttachBone"
            } else {
                "Name"
            },
        ));
    }
    for (i, entry) in project.weapons.iter().enumerate() {
        if named(&entry.info) {
            return Some((false, i, "Name"));
        }
        if entry.assets.iter().any(|name| text.contains(name)) {
            return Some((false, i, "Model"));
        }
    }
    None
}

#[cfg(test)]
mod search_tests {
    use super::{Section, issue_target, node_matches, simple_field};
    use vweapons_core::{Archetype, WeaponPackProject};

    #[test]
    fn asset_warnings_match_whole_filenames_before_suffixes() -> anyhow::Result<()> {
        let mut project = WeaponPackProject::new("test");
        for (id, model) in [("WEAPON_A", "gun"), ("WEAPON_B", "biggun")] {
            project.add_base_weapon(
                id,
                Archetype::Pistol,
                None,
                model,
                vec![format!("{model}.ydr")],
            )?;
        }
        for issue in [
            "Missing asset biggun.ydr",
            "The model biggun.ydr has no matching external texture (biggun.ytd) or embedded texture dictionary.",
            "Could not check embedded textures in biggun.ydr: file not found.",
        ] {
            assert_eq!(issue_target(&project, issue), Some((false, 1, "Model")));
        }
        assert_eq!(issue_target(&project, "Missing asset othergun.ydr"), None);
        Ok(())
    }

    #[test]
    fn repeated_drag_updates_only_invalidate_selected_xml() {
        use super::{Drawer, PreviewLine, invalidate_drag_preview};
        for value in ["10", "20", "30"] {
            let lines = std::sync::Arc::new(vec![PreviewLine::new(value)]);
            let mut preview = Some((Drawer::SelectedXml, lines.clone(), 0));
            invalidate_drag_preview(&mut preview);
            assert!(preview.is_none());
            let mut file = Some((Drawer::File("weapons.meta".into()), lines, 0));
            invalidate_drag_preview(&mut file);
            assert!(file.is_some());
        }
    }

    #[test]
    fn preview_text_contrasts_with_every_theme_and_tracks_the_accent() {
        use super::{
            ACCENT, FG, PALETTE, PREVIEW_STRING, SIDEBAR, preferences::Theme, preview_color,
            theme_color,
        };
        fn luminance(color: gpui::Rgba) -> f32 {
            let linear = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        }
        let previous = PALETTE.with(|cell| cell.get());
        for theme in [Theme::Carbon, Theme::Black, Theme::Light] {
            for accent in [ACCENT, 0x60a5fa, 0x34d399, 0xc084fc] {
                PALETTE.with(|cell| cell.set((theme, accent)));
                let background = luminance(gpui::rgb(theme_color(SIDEBAR)));
                assert_eq!(
                    preview_color(ACCENT).h,
                    gpui::Hsla::from(gpui::rgb(accent)).h
                );
                for token in [FG, ACCENT, PREVIEW_STRING] {
                    let text = luminance(preview_color(token).to_rgb());
                    let contrast = (text.max(background) + 0.05) / (text.min(background) + 0.05);
                    assert!(
                        contrast >= 4.5,
                        "{theme:?}, {token:x} has contrast {contrast}"
                    );
                }
            }
        }
        PALETTE.with(|cell| cell.set(previous));
    }

    #[test]
    fn attachment_choices_include_all_generated_bones_and_allow_custom_text() {
        for kind in vweapons_core::ComponentKind::ALL {
            let bone = kind.weapon_bone();
            assert!(super::field_choices("WeaponAttachBone", bone).contains(&bone));
        }
        assert!(super::field_choices("WeaponAttachBone", "CustomBone").is_empty());
    }

    #[test]
    fn modified_label_uses_singular_for_the_first_day() {
        let now = std::time::SystemTime::now();
        let hours_ago =
            |hours: u64| super::modified_label(now - std::time::Duration::from_secs(3600 * hours));
        assert_eq!(hours_ago(23), "Modified 23 hr ago");
        assert_eq!(hours_ago(24), "Modified 1 day ago");
        assert_eq!(hours_ago(47), "Modified 1 day ago");
        assert_eq!(hours_ago(48), "Modified 2 days ago");
    }

    #[test]
    fn sound_set_only_appears_in_audio_and_vfx() {
        for section in [
            Section::General,
            Section::Ballistics,
            Section::Ammo,
            Section::Recoil,
            Section::Effects,
            Section::Aim,
        ] {
            assert_eq!(
                simple_field(false, section, "Audio"),
                section == Section::Effects
            );
        }
        assert!(Section::of("Audio") == Section::Effects);
    }

    #[test]
    fn sizes_keep_small_exports_visible() {
        assert_eq!(super::display_size(17), "17 B");
        assert_eq!(super::display_size(2048), "2.0 KiB");
        assert_eq!(super::display_size(1 << 20), "1.00 MiB");
        assert_eq!(super::display_size(1 << 30), "1.00 GiB");
    }
    #[test]
    fn panes_reserve_editor_space() {
        let mut panes = super::Panes::default();
        panes.layout(1200., false);
        assert_eq!(panes.width, [244., 320.]);
        panes.layout(920., false);
        assert_eq!(panes.width, [244., 0.]);
        panes.toggle(1);
        panes.layout(920., false);
        assert_eq!(panes.width, [0., 320.]);
        panes.toggle(1);
        panes.layout(920., false);
        assert_eq!(panes.width, [244., 0.]);
        panes.reveal(1);
        panes.preferred = [580., 510.];
        panes.layout(1100., false);
        assert_eq!(panes.width, [196., 432.]);
        panes.hidden[0] = true;
        panes.layout(1800., false);
        assert_eq!(panes.width, [0., 510.]);
        panes.layout(1800., true);
        assert_eq!(panes.width, [0., 0.]);
    }
    #[test]
    fn search_includes_nested_fields_and_issues_match_whole_ids() -> anyhow::Result<()> {
        let mut p = WeaponPackProject::new("test");
        for id in ["WEAPON_A", "WEAPON_AB"] {
            p.add_base_weapon(id, Archetype::Pistol, None, "sample", vec![])?;
        }
        assert!(node_matches(&p.weapons[0].info, "damage"));
        assert!(node_matches(&p.weapons[0].info, "sample"));
        assert!(!node_matches(&p.weapons[0].info, "absent"));
        let nested = super::Node::parse(r#"<Item><Fx><Flash value="Muzzle"/></Fx></Item>"#)?;
        assert!(node_matches(&nested, "muzzle"));
        assert_eq!(
            issue_target(
                &p,
                "The weapon IDs WEAPON_AB and WEAPON_AB resolve to the same game ID."
            ),
            Some((false, 1, "Name"))
        );
        Ok(())
    }
}
