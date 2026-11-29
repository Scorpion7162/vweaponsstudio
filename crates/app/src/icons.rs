use gpui::{AssetSource, SharedString, Styled, Svg, px, rgb, svg};
use std::borrow::Cow;

pub struct Icons;

const PATHS: &[(&str, &str)] = &[
    (
        "settings",
        "M8 5a3 3 0 1 1 0 6 3 3 0 0 1 0-6Zm0-3v2m0 8v2M2 8h2m8 0h2M3.5 3.5 5 5m6 6 1.5 1.5m0-9L11 5m-6 6-1.5 1.5",
    ),
    ("back", "m7 3-5 5 5 5M2 8h12"),
    ("edit", "m2 10 8-8 4 4-8 8H2z M8 4l4 4"),
    ("chart", "M2 2v12h12M5 11V8m3 3V5m3 6V3"),
    ("appearance", "M3 3h10v8H3z M6 14h4 M8 11v3"),
    ("refresh", "M13 6A5 5 0 1 0 13 11m0-9v4H9"),
    ("build", "M2 3h12v3H2z M4 6v7h8V6 M6 9h4"),
    (
        "help",
        "M8 11v1m-2-7a2 2 0 1 1 3 2c-1 1-1 1-1 2M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1",
    ),
    ("smg", "M1 4h11v2h3v2H9v5H6L5 8H3v3H1z M4 4V2"),
    ("rifle", "M1 6h4l2-2h6v2h2v2H8l-1 4H5V8H1z M9 8l2 3H8"),
    ("shotgun", "M1 8h3l2-2h9v2H9l-1 2H6l-2 2H1z M9 8h5"),
    (
        "sniper",
        "M1 8h4l2-2h5l1 1h2v2H9l-1 3H5V9H1z M7 3h5v2H7z M8 5v1m3-1v1",
    ),
    (
        "ball",
        "M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2z M5 3c3 2 3 8 0 10 M11 3c-3 2-3 8 0 10",
    ),
    ("heavy", "M2 4h9v2h4v4h-5v3H4V9H1V6h1z M11 7h4m-10 3h3"),
    ("melee", "m3 12 8-9 3-1-1 3-8 9z M2 10l4 4 M2 14l1-1"),
    ("delete", "M3 4h10 M6 4V2h4v2 M4 4l1 10h6l1-10 M7 6v6m2-6v6"),
    ("check", "m3 8 3 3 7-7"),
    ("folder", "M2 4h5l2 2h5a1 1 0 0 1 1 1v6H1V5a1 1 0 0 1 1-1Z"),
    ("file", "M4 1.5h5l3 3v10H4z M9 1.5v3h3 M6 8h4 M6 11h4"),
    (
        "mesh",
        "m8 1.5 6 3.5v6L8 14.5 2 11V5z M2 5l6 3.5L14 5 M8 8.5v6",
    ),
    ("weapon", "M2 4h12v3H9l-1 3H6l-1.5 3h-3L4 7H2z M7 7l-1 3"),
    ("search", "M11 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0Zm-1 3 4 4"),
    ("save", "M2 2h10l2 2v10H2z M5 2v4h6V2 M5 14v-4h6v4"),
    ("chevron-down", "m4 6 4 4 4-4"),
    ("chevron-right", "m6 4 4 4-4 4"),
    ("close", "M4 4l8 8 M12 4l-8 8"),
    ("add", "M8 3v10 M3 8h10"),
    ("copy", "M5 5h8v9H5z M3 11H2V2h8v1"),
    ("code", "m5 5-3 3 3 3 m6-6 3 3-3 3 M9 3l-2 10"),
];

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(PATHS.iter().find(|(name, _)| *name == path).map(|(_, data)| {
            Cow::Owned(format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="{data}" fill="none" stroke="black" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            ).into_bytes())
        }))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(PATHS.iter().map(|(name, _)| (*name).into()).collect())
    }
}

pub fn icon(name: &'static str) -> Svg {
    svg()
        .path(name)
        .size(px(14.))
        .flex_shrink_0()
        .text_color(rgb(0x9cabbc))
}
