use super::*;
use gpui::{
    ClipboardItem, Div, ElementInputHandler, EntityInputHandler, KeyDownEvent, MouseButton, Pixels,
    Point, Stateful, UTF16Selection, canvas, div, fill, point, rgb, rgba,
};
use std::ops::{Deref, Range};
use unicode_segmentation::UnicodeSegmentation;

mod layout;
use layout::Layout;

#[derive(Clone, Default)]
struct Snapshot {
    text: Secret,
    anchor: usize,
    head: usize,
}

#[derive(Default)]
pub(super) struct Editor {
    state: Snapshot,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    marked: Option<Range<usize>>,
    layout: Layout,
    reveal: bool,
}

impl From<String> for Editor {
    fn from(text: String) -> Self {
        let text = text.replace(['\n', '\r'], " ");
        let end = text.len();
        Self {
            state: Snapshot {
                text: Secret::new(text),
                anchor: end,
                head: end,
            },
            ..Default::default()
        }
    }
}

impl Deref for Editor {
    type Target = str;
    fn deref(&self) -> &str {
        &self.state.text
    }
}

// Native selections use UTF-16. Internal offsets are always UTF-8 boundaries.
fn bytes(text: &str, range: Range<usize>) -> Range<usize> {
    let at = |target| {
        let mut units = 0;
        for (i, ch) in text.char_indices() {
            if units >= target {
                return i;
            }
            units += ch.len_utf16();
        }
        text.len()
    };
    at(range.start)..at(range.end.max(range.start))
}

impl Editor {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
    fn selection(&self) -> Range<usize> {
        let (a, b) = (self.state.anchor, self.state.head);
        a.min(b)..a.max(b)
    }
    fn utf16(&self, range: Range<usize>) -> Range<usize> {
        let start = self[..range.start].encode_utf16().count();
        start..start + self[range].encode_utf16().count()
    }
    fn select(&mut self, range: Range<usize>) {
        self.state.anchor = range.start;
        self.state.head = range.end;
    }
    fn go(&mut self, index: usize, extend: bool) {
        self.marked = None;
        if !extend {
            self.state.anchor = index;
        }
        self.state.head = index;
    }

    fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        composing: bool,
        selected: Option<Range<usize>>,
    ) {
        let text = Secret::new(text.chars().filter(|c| !c.is_control()).collect());
        if self.marked.is_none() {
            if self.undo.len() == 64 {
                self.undo.remove(0);
            }
            self.undo.push(self.state.clone());
        }
        self.redo.clear();
        let mut next = Secret::new(String::with_capacity(self.len() - range.len() + text.len()));
        next.push_str(&self[..range.start]);
        next.push_str(&text);
        next.push_str(&self[range.end..]);
        self.layout = Layout::default();
        self.state.text = next;
        let end = range.start + text.len();
        self.marked = (composing && !text.is_empty()).then_some(range.start..end);
        self.select(
            selected
                .map(|r| {
                    let r = bytes(&text, r);
                    range.start + r.start..range.start + r.end
                })
                .unwrap_or(end..end),
        );
    }

    fn undo(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(state) = from.pop() {
            to.push(std::mem::replace(&mut self.state, state));
            self.layout = Layout::default();
            self.marked = None;
        }
    }

    fn step(&self, forward: bool, word: bool) -> usize {
        let head = self.state.head;
        if word {
            if forward {
                self.unicode_word_indices()
                    .map(|(i, s)| i + s.len())
                    .find(|&i| i > head)
                    .unwrap_or(self.len())
            } else {
                self.unicode_word_indices()
                    .rev()
                    .map(|(i, _)| i)
                    .find(|&i| i < head)
                    .unwrap_or(0)
            }
        } else if forward {
            self.grapheme_indices(true)
                .map(|(i, _)| i)
                .find(|&i| i > head)
                .unwrap_or(self.len())
        } else {
            self.grapheme_indices(true)
                .rev()
                .map(|(i, _)| i)
                .find(|&i| i < head)
                .unwrap_or(0)
        }
    }
}

impl Field {
    fn secret(self) -> bool {
        matches!(self, Self::Password | Self::Confirm)
    }
}

impl Panel {
    fn editor(&self, field: Field) -> &Editor {
        match field {
            Field::Name => &self.name,
            Field::Pattern => &self.pattern,
            Field::Password => &self.form.password,
            Field::Confirm => &self.form.confirm,
        }
    }
    fn editor_mut(&mut self, field: Field) -> &mut Editor {
        match field {
            Field::Name => &mut self.name,
            Field::Pattern => &mut self.pattern,
            Field::Password => &mut self.form.password,
            Field::Confirm => &mut self.form.confirm,
        }
    }
    fn active(&self) -> Option<&Editor> {
        self.field.map(|field| self.editor(field))
    }
    fn edited(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.error = None;
        self.message = None;
        if self.field == Some(Field::Name) && self.name.marked.is_none() {
            self.prepare(cx);
        }
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn selection_changed(&self, w: &Window, cx: &mut Context<Self>) {
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    pub(super) fn focus_field(&mut self, field: Field, w: &mut Window, cx: &mut Context<Self>) {
        self.unmark_text(w, cx);
        self.field = Some(field);
        let e = self.editor_mut(field);
        e.select(0..e.len());
        e.reveal = true;
        w.focus(&self.focus, cx);
        self.selection_changed(w, cx);
    }

    fn tab(&mut self, backwards: bool, w: &mut Window, cx: &mut Context<Self>) {
        let mut fields = Vec::new();
        if self.mode == Mode::Create {
            fields.push(Field::Name);
        }
        if self.form.editing
            || (self.mode == Mode::Create && self.options(cx).protection == Protection::Ask)
        {
            fields.extend([Field::Password, Field::Confirm]);
        }
        if self.mode != Mode::Create || self.expanded {
            fields.push(Field::Pattern);
        }
        if backwards {
            fields.reverse();
        }
        let index = fields
            .iter()
            .position(|f| Some(*f) == self.field)
            .map_or(0, |i| (i + 1) % fields.len());
        self.focus_field(fields[index], w, cx);
    }

    pub(super) fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = k.modifiers;
        if self.active().is_some_and(|e| e.marked.is_some()) {
            return;
        }
        if k.key == "escape" {
            if self.field.take().is_some() {
                cx.notify();
                cx.stop_propagation();
            } else if self.owner.is_some() {
                self.close(w, cx);
            }
            return;
        }
        if self.busy() || matches!(self.phase, Phase::Done(..)) {
            return;
        }
        if k.key == "tab" {
            self.tab(m.shift, w, cx);
            cx.stop_propagation();
            return;
        }
        let Some(field) = self.field else { return };
        let shortcut = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control && !m.alt
        };
        let word = if cfg!(target_os = "macos") {
            m.alt
        } else {
            m.control
        };
        let e = self.editor_mut(field);
        let selection = e.selection();
        let mut changed = false;
        match k.key.as_str() {
            "a" if shortcut => e.select(0..e.len()),
            "c" | "x" if shortcut => {
                if !field.secret() && !selection.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        e[selection.clone()].to_owned(),
                    ));
                    if k.key == "x" {
                        e.replace(selection, "", false, None);
                        changed = true;
                    }
                }
            }
            "v" if shortcut => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, w, cx);
                }
                cx.stop_propagation();
                return;
            }
            "z" | "y" if shortcut => {
                e.undo(m.shift || k.key == "y");
                changed = true;
            }
            "home" | "end" => e.go(if k.key == "home" { 0 } else { e.len() }, m.shift),
            "left" | "right" => {
                let right = k.key == "right";
                let end = right != e.layout.rtl_at(e.state.head);
                let target = if m.platform && cfg!(target_os = "macos") {
                    if end { e.len() } else { 0 }
                } else if !m.shift && !selection.is_empty() {
                    if end { selection.end } else { selection.start }
                } else if word {
                    e.step(end, true)
                } else {
                    e.layout
                        .neighbor(e.state.head, right)
                        .unwrap_or_else(|| e.step(end, false))
                };
                e.go(target, m.shift);
            }
            "delete" | "backspace" => {
                if selection.is_empty() {
                    let forward = k.key == "delete";
                    let next = if m.platform && cfg!(target_os = "macos") {
                        if forward { e.len() } else { 0 }
                    } else {
                        e.step(forward, word)
                    };
                    e.go(next, true);
                }
                let range = e.selection();
                if !range.is_empty() {
                    e.replace(range, "", false, None);
                    changed = true;
                }
            }
            "enter" => {
                if field == Field::Pattern && !self.pattern.is_empty() {
                    self.apply_rule(cx);
                } else if field == Field::Password {
                    self.focus_field(Field::Confirm, w, cx);
                } else {
                    self.field = None;
                    cx.notify();
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        }
        if changed {
            self.edited(w, cx);
        } else {
            self.selection_changed(w, cx);
        }
        cx.stop_propagation();
    }
}

impl Panel {
    pub(super) fn input(
        &self,
        key: &'static str,
        field: Field,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let focused = self.field == Some(field);
        let entity = cx.entity();
        let reveal = focused && self.editor(field).reveal;
        let scroll = self.scroll.clone();
        div()
            .id(key)
            .aria_label(tr(key))
            .cursor_text()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .border_1()
            .border_color(if focused {
                rgba(0x087affff)
            } else {
                rgba(0x88888846)
            })
            .bg(rgba(0x88888810))
            .h(px(29.))
            .px(px(8.))
            .rounded(px(7.))
            .child(
                div().overflow_hidden().w_full().h(px(18.)).child(
                    canvas(
                        move |bounds: Bounds<Pixels>, w, _| {
                            if reveal {
                                let area = scroll.bounds();
                                if area.size.height > px(0.) {
                                    let offset = scroll.offset();
                                    let delta = (area.top() - bounds.top() + px(12.)).max(px(0.))
                                        + (area.bottom() - bounds.bottom() - px(12.)).min(px(0.));
                                    if delta != px(0.) {
                                        w.on_next_frame(move |w, _| {
                                            scroll.set_offset(point(offset.x, offset.y + delta));
                                            w.refresh();
                                        });
                                    }
                                }
                            }
                        },
                        move |bounds, _, w, cx| {
                            entity.update(cx, |panel, cx| {
                                if focused {
                                    w.handle_input(
                                        &panel.focus,
                                        ElementInputHandler::new(bounds, cx.entity()),
                                        cx,
                                    );
                                }
                                let masked = field.secret() && !panel.form.visible;
                                let active = focused && panel.focus.is_focused(w);
                                let editor = panel.editor_mut(field);
                                editor.reveal = false;
                                editor.paint(bounds, tr(key), masked, active, w, cx);
                            })
                        },
                    )
                    .size_full(),
                ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, event: &gpui::MouseDownEvent, w, cx| {
                    p.unmark_text(w, cx);
                    w.focus(&p.focus, cx);
                    let extend = p.field == Some(field) && event.modifiers.shift;
                    p.field = Some(field);
                    let e = p.editor_mut(field);
                    let index = e.layout.hit(event.position.x);
                    if event.click_count >= 3 || (field.secret() && event.click_count == 2) {
                        e.select(0..e.len());
                    } else if event.click_count == 2 {
                        let range = e
                            .split_word_bound_indices()
                            .map(|(i, s)| i..i + s.len())
                            .find(|r| r.contains(&index) || index == e.len() && r.end == index);
                        if let Some(range) = range {
                            e.select(range);
                        }
                    } else {
                        e.go(index, extend);
                    }
                    p.selection_changed(w, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(move |p, event: &gpui::MouseMoveEvent, w, cx| {
                if event.dragging() && p.field == Some(field) {
                    let e = p.editor_mut(field);
                    e.go(e.layout.hit(event.position.x), true);
                    p.selection_changed(w, cx);
                }
            }))
    }

    fn insert(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        composing: bool,
        selected: Option<Range<usize>>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.field else { return };
        let e = self.editor_mut(field);
        let target = range
            .map(|r| bytes(e, r))
            .or_else(|| e.marked.clone())
            .unwrap_or_else(|| e.selection());
        e.replace(target, text, composing, selected);
        self.edited(w, cx);
    }
}

impl EntityInputHandler for Panel {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let e = self.active()?;
        let r = bytes(e, range);
        *actual = Some(e.utf16(r.clone()));
        if self.field?.secret() {
            return Some("•".repeat(e[r].encode_utf16().count()));
        }
        Some(e[r].into())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let e = self.active()?;
        Some(UTF16Selection {
            range: e.utf16(e.selection()),
            reversed: e.state.head < e.state.anchor,
        })
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.field {
            let e = self.editor_mut(field);
            e.select(bytes(e, range));
            self.selection_changed(w, cx);
        }
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.active()?.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let e = self.active()?;
        Some(e.utf16(e.marked.clone()?))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.field
            && self.editor_mut(field).marked.take().is_some()
        {
            self.edited(w, cx);
        }
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert(range, text, false, None, w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert(range, text, true, selected, w, cx);
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.selection_bounds_for_range(range, bounds, w, cx)
            .into_iter()
            .reduce(|a, b| a.union(&b))
    }
    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.active()
            .map_or_else(Vec::new, |e| e.layout.rects(bytes(e, range)))
    }
    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let e = self.active()?;
        let i = e.layout.hit(position.x);
        Some(e.utf16(i..i).start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    #[gpui::test]
    fn drag_selects_part_of_a_pattern(cx: &mut TestAppContext) {
        let (panel, cx) = cx.add_window_view(|_, cx| {
            let mut p = Panel::defaults(cx);
            p.pattern = "*.bak".to_owned().into();
            p
        });
        cx.run_until_parked();
        let [a, b] = cx.update(|_, c| {
            let e = &panel.read(c).pattern;
            [2, 5].map(|i| e.layout.rects(i..i)[0].center())
        });
        cx.simulate_mouse_down(a, MouseButton::Left, Default::default());
        cx.simulate_mouse_move(b, MouseButton::Left, Default::default());
        cx.simulate_mouse_up(b, MouseButton::Left, Default::default());
        cx.update(|_, c| assert_eq!(panel.read(c).pattern.selection(), 2..5));
        cx.simulate_keystrokes("l o g");
        cx.update(|_, c| assert_eq!(&*panel.read(c).pattern, "*.log"));
    }

    #[gpui::test]
    fn native_editing_and_shortcuts(cx: &mut TestAppContext) {
        let (panel, cx) = cx.add_window_view(|w, cx| {
            let mut p = Panel::defaults(cx);
            p.mode = Mode::Create;
            p.expanded = true;
            p.name = "Atlos".to_owned().into();
            p.pattern = "*.bak".to_owned().into();
            p.patch.protection = Some(Protection::Ask);
            p.focus_field(Field::Name, w, cx);
            p
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("end left backspace a");
        cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlas"));
        cx.simulate_keystrokes("home right shift-right");
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        cx.simulate_keystrokes(&format!("{primary}-c end {primary}-v"));
        cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlast"));
        cx.simulate_keystrokes(&format!("{primary}-z {primary}-shift-z"));
        cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlast"));
        cx.simulate_keystrokes(&format!("shift-left {primary}-x"));
        cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlas"));
        cx.simulate_keystrokes("shift-tab home right right shift-end l o g");
        cx.update(|_, c| assert_eq!(&*panel.read(c).pattern, "*.log"));
        cx.simulate_keystrokes("tab end");
        cx.update(|w, c| {
            panel.update(c, |p, c| {
                p.replace_text_in_range(None, " فارسی ", w, c);
                p.replace_and_mark_text_in_range(None, "e", Some(1..1), w, c);
                assert_eq!(p.marked_text_range(w, c), Some(12..13));
                p.replace_text_in_range(None, "é", w, c);
                assert_eq!(&*p.name, "Atlas فارسی é");
                assert!(p.marked_text_range(w, c).is_none());
            })
        });
        cx.simulate_keystrokes("tab");
        cx.update(|w, c| {
            panel.update(c, |p, c| {
                p.replace_text_in_range(None, "a🧑‍💻b", w, c);
                p.set_selected_text_range(1..6, w, c);
                assert_eq!(p.selected_text_range(false, w, c).unwrap().range, 1..6);
                p.form.visible = true;
                c.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|w, c| {
            panel.update(c, |p, c| {
                p.form.visible = false;
                assert_eq!(p.selected_text_range(false, w, c).unwrap().range, 1..6);
                assert_eq!(&*p.form.password, "a🧑‍💻b");
            })
        });
        cx.simulate_keystrokes("delete end backspace");
        cx.update(|_, c| assert_eq!(&*panel.read(c).form.password, "a"));
    }
}
