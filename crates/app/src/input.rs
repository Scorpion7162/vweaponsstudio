use super::*;
use std::{cell::RefCell, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Commands,
    SettingsQuery,
    Filter,
    Draft,
    Reduction,
    Folder,
    Setting(SettingField),
    Inventory(String, bool),
    Property(Vec<usize>, Option<usize>),
    Choice(Vec<usize>, Option<usize>),
    Stat(usize, usize, bool),
}
use Target::*;

impl Target {
    fn form(&self) -> Option<usize> {
        match self {
            Stat(..) | Property(..) => Some(0),
            Setting(..) => Some(1),
            Inventory(..) => Some(2),
            _ => None,
        }
    }
}
#[derive(Clone)]
struct Stop {
    target: Target,
    value: String,
    bounds: Bounds<Pixels>,
}
#[derive(Default)]
pub(crate) struct Navigation {
    stops: Rc<RefCell<Vec<Stop>>>,
    pub(super) scroll: [ScrollHandle; 3],
}
impl Navigation {
    pub(super) fn clear(&self) {
        self.stops.borrow_mut().clear();
    }
    fn next(&self, current: &Target, back: bool) -> Option<Stop> {
        let form = current.form()?;
        let stops = self.stops.borrow();
        let fields: Vec<_> = stops
            .iter()
            .filter(|stop| stop.target.form() == Some(form))
            .collect();
        let len = fields.len();
        if len < 2 {
            return None;
        }
        let i = fields.iter().position(|stop| &stop.target == current)?;
        Some(fields[(i + if back { len - 1 } else { 1 }) % len].clone())
    }
    fn reveal(&self, stop: &Stop) {
        let Some(form) = stop.target.form() else {
            return;
        };
        let scroll = &self.scroll[form];
        let view = scroll.bounds();
        let mut offset = scroll.offset();
        let margin = px(10.);
        if stop.bounds.top() < view.top() + margin {
            offset.y += view.top() + margin - stop.bounds.top();
        } else if stop.bounds.bottom() > view.bottom() - margin {
            offset.y += view.bottom() - margin - stop.bounds.bottom();
        } else {
            return;
        }
        scroll.set_offset(offset);
    }
}

#[derive(Default, Clone)]
struct Buffer {
    text: String,
    anchor: usize,
    caret: usize,
    marked: Option<Range<usize>>,
}
fn byte(text: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, ch) in text.char_indices() {
        n += ch.len_utf16();
        if n > units {
            return i;
        }
    }
    text.len()
}
impl Buffer {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    fn utf16(&self, r: Range<usize>) -> Range<usize> {
        self.text[..r.start].encode_utf16().count()..self.text[..r.end].encode_utf16().count()
    }
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        // Platform selections may be reversed or extend past the current composition.
        let start = byte(&self.text, r.start);
        let end = byte(&self.text, r.end);
        start.min(end)..start.max(end)
    }
    fn select(&mut self, index: usize, extend: bool) {
        self.caret = index;
        if !extend {
            self.anchor = index
        }
        self.marked = None;
    }
    fn adjacent(&self, right: bool, word: bool) -> usize {
        let i = self.caret;
        if right {
            let rest = &self.text[i..];
            if word {
                rest.unicode_word_indices()
                    .map(|(x, s)| i + x + s.len())
                    .next()
                    .unwrap_or(self.text.len())
            } else {
                i + rest.graphemes(true).next().map_or(0, str::len)
            }
        } else if word {
            self.text[..i]
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(x, _)| x)
        } else {
            self.text[..i]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(x, _)| x)
        }
    }
    fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> usize {
        let range = range
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.take())
            .unwrap_or_else(|| self.range());
        let clean = text.replace(['\r', '\n', '\t'], "");
        let end = range.start + clean.len();
        self.text.replace_range(range, &clean);
        self.select(end, false);
        clean.len()
    }
    fn navigate(&mut self, key: &str, ctrl: bool, shift: bool) -> bool {
        let r = self.range();
        match key {
            "a" if ctrl => {
                self.anchor = 0;
                self.select(self.text.len(), true);
            }
            "home" => self.select(0, shift),
            "end" => self.select(self.text.len(), shift),
            "left" | "right" => {
                let right = key == "right";
                let index = if shift || r.is_empty() {
                    self.adjacent(right, ctrl)
                } else if right {
                    r.end
                } else {
                    r.start
                };
                self.select(index, shift);
            }
            "backspace" | "delete" => {
                if r.is_empty() {
                    self.anchor = self.adjacent(key == "delete", ctrl);
                }
                self.replace(None, "");
            }
            _ => return false,
        }
        true
    }
}

struct Layout {
    line: ShapedLine,
    bounds: Bounds<Pixels>,
    origin: Point<Pixels>,
}
type Geometry = Rc<RefCell<Option<Layout>>>;
pub(crate) struct Session {
    pub target: Target,
    pub error: Option<String>,
    original: String,
    buffer: Buffer,
    undo: Vec<Buffer>,
    redo: Vec<Buffer>,
    geometry: Geometry,
    pub dragging: bool,
}
impl Session {
    pub(super) fn text(&self) -> &str {
        &self.buffer.text
    }
    pub(super) fn set_value(&mut self, text: String) {
        let caret = text.len();
        self.buffer = Buffer {
            text,
            caret,
            anchor: caret,
            ..Default::default()
        };
    }
    pub(super) fn field(&self) -> Option<(&[usize], Option<usize>)> {
        match &self.target {
            Property(path, attr) | Choice(path, attr) => Some((path, *attr)),
            Stat(index, attr, _) => Some((std::slice::from_ref(index), Some(*attr))),
            _ => None,
        }
    }
    pub(super) fn changed_field(&self) -> bool {
        self.field().is_some() && self.buffer.text != self.original
    }
    // Preview and save must write the same representation.
    pub(super) fn stored_value(&self) -> Result<std::borrow::Cow<'_, str>> {
        if !matches!(self.target, Stat(_, _, true)) {
            return Ok(self.text().into());
        }
        let rpm: f64 = self
            .text()
            .trim()
            .parse()
            .context("Enter fire rate in rounds per minute")?;
        let seconds = 60. / rpm;
        ensure!(
            seconds.is_finite() && seconds > 0.0000005,
            "Enter a positive fire rate within the supported range"
        );
        Ok(format!("{seconds:.6}").into())
    }
    fn new(target: Target, text: String) -> Self {
        let caret = text.len();
        Self {
            target,
            error: None,
            original: text.clone(),
            buffer: Buffer {
                text,
                caret,
                ..Default::default()
            },
            geometry: Default::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            dragging: false,
        }
    }
    // A field has its own history until commit. Limit retained text after large pastes.
    fn remember(stack: &mut Vec<Buffer>, value: &Buffer) {
        if value.text.len() > 32 * 1024 {
            stack.clear();
            return;
        }
        if stack.len() == 32 {
            stack.remove(0);
        }
        stack.push(value.clone());
    }
    fn cut(&mut self) -> Option<String> {
        let range = self.buffer.range();
        if range.is_empty() {
            return None;
        }
        let value = self.buffer.text[range].to_owned();
        self.checkpoint();
        self.buffer.replace(None, "");
        Some(value)
    }
    fn checkpoint(&mut self) {
        if self.buffer.marked.is_none() {
            Self::remember(&mut self.undo, &self.buffer);
            self.redo.clear();
        }
    }
    fn restore(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(previous) = from.pop() {
            Self::remember(to, &self.buffer);
            self.buffer = previous;
        }
    }
    #[cfg(all(test, windows))]
    pub fn test_position(&self, index: usize) -> Point<Pixels> {
        let layout = self.geometry.borrow();
        let l = layout.as_ref().expect("Focused input must be rendered");
        point(l.origin.x + l.line.x_for_index(index), l.bounds.center().y)
    }
    pub fn contains(&self, p: Point<Pixels>) -> bool {
        self.geometry
            .borrow()
            .as_ref()
            .is_some_and(|l| l.bounds.contains(&p))
    }
    pub fn drag(&mut self, x: Pixels) {
        if let Some(l) = self.geometry.borrow().as_ref()
            && l.line.text.as_ref() == self.buffer.text
        {
            self.buffer
                .select(l.line.closest_index_for_x(x - l.origin.x), true);
        }
    }
}

impl Editor {
    pub fn begin_input(&mut self, target: Target, text: String) {
        self.preview = None;
        self.input = Some(Session::new(target, text));
    }
    pub fn search_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialogs.settings_open = false;
        if let Some(v) = self.viewer() {
            v.expanded = false;
        }
        self.panes.reveal(0);
        self.begin_input(Filter, self.selection.weapon_filter.clone());
        window.focus(&self.focus, cx);
        cx.notify();
    }
    fn input_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.input {
            if let Some(error) = s.error.take()
                && self.error_notice.as_ref() == Some(&error)
            {
                self.error_notice = None;
                if self.status == error {
                    self.status.clear();
                }
            }
            let value = &s.buffer.text;
            match &s.target {
                Commands => self.tools.query.clone_from(value),
                SettingsQuery => self.tools.settings.clone_from(value),
                Filter => {
                    self.selection.weapon_filter.clone_from(value);
                    self.selection
                        .weapon_scroll
                        .scroll_to_item(0, ScrollStrategy::Top);
                }
                Property(..) | Stat(..) => self.preview = None,
                _ => {}
            }
        }
        cx.notify();
    }
    pub fn commit_input(&mut self) -> Result<()> {
        let Some(mut session) = self.input.take() else {
            return Ok(());
        };
        if let Err(error) = self.commit_session(&session) {
            if let Some(stop) = self
                .navigation
                .stops
                .borrow()
                .iter()
                .find(|stop| stop.target == session.target)
            {
                self.navigation.reveal(stop);
            }
            session.error = Some(format!("{error:#}"));
            self.input = Some(session);
            return Err(error);
        }
        if session.error.is_some() && session.error == self.error_notice {
            self.error_notice = None;
        }
        Ok(())
    }
    fn commit_session(&mut self, s: &Session) -> Result<()> {
        let value = &s.buffer.text;
        if let Some((path, attr)) = s.field() {
            self.preview = None;
            if s.changed_field() {
                self.apply_field(path, attr, &s.stored_value()?)?;
            }
            return Ok(());
        }
        match &s.target {
            Setting(field) if *value != s.original => {
                let mut prefs = self.preferences.clone();
                field.apply(&mut prefs, value)?;
                self.apply_preferences(prefs)?;
            }
            Draft => {
                if let Some(draft) = &mut self.weapon_draft {
                    draft.id.clone_from(value)
                }
            }
            Reduction => {
                parse_reduction(value).context("Enter a reduction between 0 and 99 percent")?;
                self.textures.texture_reduction.clone_from(value);
            }
            Folder => {
                if let Some(workbench::OrganiseMenu::NewFolder { name, .. }) =
                    &mut self.dialogs.organise_menu
                {
                    name.clone_from(value)
                }
            }
            Inventory(id, weight) => self.set_inventory_value(id, *weight, value)?,
            _ => {}
        }
        Ok(())
    }
    pub fn input_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(s) = &mut self.input else {
            return false;
        };
        if matches!(s.target, Choice(..)) && key.key != "escape" {
            return true;
        }
        let ctrl = shortcut_modifier(&key.modifiers);
        if s.buffer.marked.is_some() {
            return true;
        }
        if s.target == Commands && key.key == "enter" {
            let result = self.run_first();
            self.report(result, cx);
            return true;
        }
        if ctrl && matches!(key.key.as_str(), "z" | "y") {
            s.restore(key.key == "y" || key.modifiers.shift);
            self.input_changed(cx);
            window.prevent_default();
            cx.stop_propagation();
            return true;
        }
        if (key.key == "backspace" && (s.buffer.caret > 0 || !s.buffer.range().is_empty()))
            || (key.key == "delete"
                && (s.buffer.caret < s.buffer.text.len() || !s.buffer.range().is_empty()))
        {
            s.checkpoint();
        }
        let b = &mut s.buffer;
        match key.key.as_str() {
            "escape" => {
                if s.error.is_some() && s.error == self.error_notice {
                    self.error_notice = None;
                    self.status.clear();
                }
                match s.target {
                    Property(..) | Stat(..) | Choice(..) => {
                        self.stat_drag = None;
                        self.scrub = None;
                        self.preview = None;
                    }
                    Filter => self.selection.weapon_filter.clear(),
                    Folder => {
                        self.dialogs.organise_menu = None;
                        self.dialogs.entry_menu = None;
                    }
                    _ => {}
                }
                self.input = None;
            }
            "up" | "down" if s.target == Filter => self.navigate_sidebar(&key.key),
            "enter" | "tab" => {
                let search = s.target == Filter && key.key == "enter";
                let next = if key.key == "tab" {
                    self.navigation.next(&s.target, key.modifiers.shift)
                } else {
                    None
                };
                window.prevent_default();
                cx.stop_propagation();
                let create = s.target == Folder && key.key == "enter";
                let result = self.commit_input().and_then(|()| {
                    if search {
                        self.navigate_sidebar("enter");
                    }
                    if let Some(next) = next {
                        self.navigation.reveal(&next);
                        self.begin_input(next.target, next.value);
                    }
                    if create {
                        self.create_sidebar_folder()
                    } else {
                        Ok(())
                    }
                });
                self.report(result, cx);
                return true;
            }
            "x" if ctrl => {
                if let Some(text) = s.cut() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            "c" if ctrl => {
                if !b.range().is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(b.text[b.range()].to_owned()));
                }
            }
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    s.checkpoint();
                    s.buffer.replace(None, &text);
                }
            }
            "s" | "e" | "f" | "," | "comma" if ctrl => {
                if let Err(err) = self.commit_input() {
                    self.report(Err(err), cx);
                    return true;
                }
                if matches!(key.key.as_str(), "f" | "," | "comma") {
                    self.start_job(cx);
                }
                return false;
            }
            k => {
                if !b.navigate(k, ctrl, key.modifiers.shift) {
                    return true;
                }
            }
        }
        window.prevent_default();
        cx.stop_propagation();
        if matches!(
            key.key.as_str(),
            "delete" | "backspace" | "x" | "v" | "escape"
        ) {
            self.input_changed(cx);
        } else {
            cx.notify();
        }
        true
    }
    pub fn text_input(
        &self,
        id: impl Into<ElementId>,
        target: Target,
        value: String,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.input.as_ref().filter(|s| s.target == target);
        let geometry: Geometry = active.map(|s| s.geometry.clone()).unwrap_or_default();
        let paint = geometry.clone();
        let stop = target
            .form()
            .map(|_| (self.navigation.stops.clone(), target.clone(), value.clone()));
        let entity = cx.entity();
        let focus = self.focus.clone();
        let selection = active.map(|s| (s.buffer.range(), s.buffer.caret));
        let content = active.map_or_else(|| value.clone(), |s| s.buffer.text.clone());
        let empty = content.is_empty();
        let display: SharedString = if empty { hint.into() } else { content.into() };
        div()
            .id(id)
            .cursor_text()
            .min_w_0()
            .flex_1()
            .h(px(26.))
            .relative()
            .when_some(active.and_then(|s| s.error.clone()), |d, error| {
                d.border_1()
                    .border_color(rgb(0xf87171))
                    .bg(rgb(0x521d22))
                    .child(
                        div().absolute().top(relative(1.)).left_0().child(
                            deferred(
                                anchored().snap_to_window_with_margin(px(8.)).child(
                                    div()
                                        .w(px(260.))
                                        .p_2()
                                        .rounded_md()
                                        .bg(rgb(0x671e26))
                                        .text_size(px(12.))
                                        .text_color(rgb(0xffeeee))
                                        .child(format!("{error} · Esc to cancel")),
                                ),
                            )
                            .with_priority(4),
                        ),
                    )
            })
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if this.transferring {
                        return;
                    }
                    if this.input.as_ref().is_none_or(|s| s.target != target) {
                        if let Err(err) = this.commit_input() {
                            this.report(Err(err), cx);
                            return;
                        }
                        this.begin_input(target.clone(), value.clone());
                    }
                    if let Some(s) = &mut this.input {
                        s.geometry = geometry.clone();
                        let index = geometry
                            .borrow()
                            .as_ref()
                            .filter(|l| l.line.text.as_ref() == s.buffer.text)
                            .map_or(0, |l| {
                                l.line.closest_index_for_x(event.position.x - l.origin.x)
                            });
                        if event.click_count >= 2 {
                            s.buffer.anchor = 0;
                            s.buffer.select(s.buffer.text.len(), true);
                        } else {
                            s.buffer.select(index, event.modifiers.shift);
                        }
                        s.dragging = true;
                    }
                    window.focus(&this.focus, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        if let Some((stops, target, value)) = stop {
                            stops.borrow_mut().push(Stop {
                                target,
                                value,
                                bounds,
                            });
                        }
                    },
                    move |bounds, _, window, cx| {
                        let style = window.text_style();
                        let run = TextRun {
                            len: display.len(),
                            font: style.font(),
                            color: if empty {
                                rgb(theme_color(MUTED)).into()
                            } else {
                                style.color
                            },
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(
                            display,
                            style.font_size.to_pixels(window.rem_size()),
                            &[run],
                            None,
                        );
                        let height = window.line_height();
                        let mut origin =
                            bounds.origin + point(px(0.), (bounds.size.height - height) / 2.);
                        if let Some((r, caret)) = selection {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, entity),
                                cx,
                            );
                            let pos = line.x_for_index(caret);
                            let previous = paint
                                .borrow()
                                .as_ref()
                                .map_or(px(0.), |l| l.bounds.left() - l.origin.x);
                            let limit = (line.width + px(2.) - bounds.size.width).max(px(0.));
                            let scroll = previous
                                .min(pos)
                                .min(limit)
                                .max(pos + px(2.) - bounds.size.width);
                            origin.x -= scroll;
                            if !r.is_empty() {
                                window.paint_quad(fill(
                                    Bounds {
                                        origin: origin + point(line.x_for_index(r.start), px(0.)),
                                        size: size(
                                            line.x_for_index(r.end) - line.x_for_index(r.start),
                                            height,
                                        ),
                                    },
                                    rgba((theme_color(FOCUS) << 8) | 0x64),
                                ));
                            }
                            window.paint_quad(fill(
                                Bounds {
                                    origin: origin + point(pos, px(0.)),
                                    size: size(px(1.5), height),
                                },
                                rgb(theme_color(ACCENT)),
                            ));
                        }
                        let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
                        paint.replace(Some(Layout {
                            line,
                            bounds,
                            origin,
                        }));
                    },
                )
                .size_full(),
            )
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let b = &self.input.as_ref()?.buffer;
        let range = b.bytes(r);
        *actual = Some(b.utf16(range.clone()));
        Some(b.text[range].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let b = &self.input.as_ref()?.buffer;
        Some(UTF16Selection {
            range: b.utf16(b.range()),
            reversed: b.caret < b.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let b = &self.input.as_ref()?.buffer;
        b.marked.clone().map(|r| b.utf16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.input {
            s.buffer.marked = None;
            cx.notify();
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = &mut self.input {
            s.checkpoint();
            s.buffer.replace(r, text);
            self.input_changed(cx);
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = &mut self.input {
            s.checkpoint();
            let b = &mut s.buffer;
            let inserted = b.replace(r, text);
            let start = b.caret - inserted;
            if inserted != 0 {
                b.marked = Some(start..b.caret);
            }
            if let Some(sel) = selected {
                let clean = &b.text[start..b.caret];
                b.anchor = start + byte(clean, sel.start);
                b.caret = start + byte(clean, sel.end);
            }
            self.input_changed(cx);
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let s = self.input.as_ref()?;
        let g = s.geometry.borrow();
        let l = g.as_ref()?;
        let range = s.buffer.bytes(r);
        Some(Bounds::from_corners(
            point(l.origin.x + l.line.x_for_index(range.start), l.bounds.top()),
            point(
                l.origin.x + l.line.x_for_index(range.end),
                l.bounds.bottom(),
            ),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let s = self.input.as_ref()?;
        let g = s.geometry.borrow();
        let l = g.as_ref()?;
        if l.line.text.as_ref() != s.buffer.text {
            return Some(0);
        }
        let i = l.line.closest_index_for_x(p.x - l.origin.x);
        Some(s.buffer.utf16(0..i).end)
    }
}

#[cfg(test)]
mod tests {
    use super::{Buffer, Session, Target};

    #[test]
    fn fire_interval_must_remain_positive_after_rounding() {
        let rpm = |value: &str| Session::new(Target::Stat(0, 0, true), value.into());
        for value in ["0", "-1", "NaN", "inf", "120000000", "120000001"] {
            assert!(rpm(value).stored_value().is_err(), "{value}");
        }
        assert_eq!(rpm("119999999").stored_value().unwrap(), "0.000001");
        assert_eq!(rpm("600").stored_value().unwrap(), "0.100000");
    }

    #[test]
    fn cut_preserves_selection_for_undo() {
        let mut s = Session::new(Target::Filter, "héllo".into());
        assert_eq!(s.cut().as_deref(), Some("héllo"));
        assert_eq!(s.text(), "");
        s.restore(false);
        assert_eq!(&s.text()[s.buffer.range()], "héllo");
        s.restore(true);
        assert_eq!(s.text(), "");
    }
    #[test]
    fn undo_restores_selection_and_new_input_discards_redo() {
        let mut s = Session::new(Target::Filter, "old".into());
        s.checkpoint();
        s.buffer.replace(None, "new");
        s.restore(false);
        assert_eq!(s.buffer.text, "old");
        assert_eq!(s.buffer.range(), 0..3);
        s.restore(true);
        assert_eq!(s.buffer.text, "new");
        s.restore(false);
        s.checkpoint();
        s.buffer.replace(None, "different");
        s.restore(true);
        assert_eq!(s.buffer.text, "different");
        for _ in 0..40 {
            s.checkpoint();
            s.buffer.replace(None, "a");
        }
        for _ in 0..32 {
            s.restore(false);
        }
        assert_eq!(s.text(), "differentaaaaaaaa");
        assert!(s.undo.is_empty());
    }

    #[test]
    fn reversed_and_stale_platform_ranges_stay_on_character_boundaries() {
        let mut b = Buffer::default();
        b.replace(None, "a😃b");
        let end = usize::MAX;
        b.replace(Some(end..2), "X");
        assert_eq!(b.text, "aX");
    }

    #[test]
    fn selection_delete_and_utf16_ranges() {
        let mut b = Buffer::default();
        b.replace(None, "one two");
        b.navigate("a", true, false);
        assert_eq!(b.range(), 0..7);
        assert_eq!(b.text, "one two");
        b.navigate("right", false, false);
        b.navigate("backspace", true, false);
        assert_eq!(b.text, "one ");
        b.replace(None, "😃a\u{301}");
        b.navigate("left", false, true);
        assert_eq!(&b.text[b.range()], "a\u{301}");
        b.replace(None, "B\r\n");
        assert_eq!(b.text, "one 😃B");
        assert_eq!(b.utf16(4..8), 4..6);
        b.replace(Some(4..6), "new");
        assert_eq!(b.text, "one newB");
        b.navigate("home", false, false);
        b.navigate("delete", true, false);
        assert_eq!(b.text, " newB");
    }
}
