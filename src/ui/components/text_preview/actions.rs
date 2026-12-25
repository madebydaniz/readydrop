use super::*;
use gpui::{App, KeyDownEvent, MouseDownEvent, Pixels, Point};
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextAction {
    Copy,
    Mark,
    Phrase,
}

const ACTIONS: &[(TextAction, &str)] = &[
    (TextAction::Copy, "copy"),
    (TextAction::Mark, "red-word-mark"),
    (TextAction::Phrase, "red-use-phrase"),
];

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Selection {
    pub range: Range<usize>,
    revision: u64,
    section: usize,
}

pub(super) type Handler = Rc<dyn Fn(TextAction, Selection, &mut Window, &mut App)>;

impl TextPreview {
    pub(crate) fn on_selection(
        &mut self,
        handler: impl Fn(TextAction, Selection, &mut Window, &mut App) + 'static,
    ) {
        self.handler = Some(Rc::new(handler));
    }

    pub(crate) fn invalidate_actions(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.menu.close();
    }

    pub(crate) fn snapshot(&self) -> Selection {
        Selection {
            range: self.selection(),
            revision: self.revision,
            section: self.page,
        }
    }

    pub(super) fn select(&mut self, anchor: usize, caret: usize) {
        if (self.anchor, self.caret) != (anchor, caret) {
            self.invalidate_actions();
            self.anchor = anchor;
            self.caret = caret;
        }
    }

    pub(super) fn secondary(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if e.button == MouseButton::Right
            || (cfg!(target_os = "macos") && e.button == MouseButton::Left && e.modifiers.control)
        {
            self.open_menu(e.position, w, cx);
            w.prevent_default();
            cx.stop_propagation();
        }
    }

    fn open_menu(&mut self, position: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        if self.selection().is_empty() {
            return;
        }
        w.focus(&self.focus, cx);
        let token = self.snapshot();
        let entity = cx.weak_entity();
        let choices = if self.matches.is_some() {
            ACTIONS
        } else {
            &ACTIONS[..1]
        };
        self.menu.open(
            choices,
            position,
            move |action, w, cx| {
                let weak = entity.clone();
                let token = token.clone();
                w.defer(cx, move |w, cx| {
                    let _ = weak.update(cx, |v, cx| {
                        if v.focus.is_focused(w) && token == v.snapshot() {
                            v.dispatch(action, w, cx);
                        }
                    });
                });
            },
            w,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn dispatch(&self, action: TextAction, w: &mut Window, cx: &mut App) {
        if action == TextAction::Copy && self.handler.is_none() {
            self.copy(false, cx);
        } else if (action == TextAction::Copy || self.matches.is_some())
            && let Some(handler) = self.handler.clone()
        {
            let token = self.snapshot();
            w.defer(cx, move |w, cx| handler(action, token, w, cx));
        }
    }

    pub(super) fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(w) {
            return;
        }
        let k = &e.keystroke;
        let key = k.key.as_str();
        let m = k.modifiers;
        let shortcut = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control && !m.alt
        };
        if self.menu.key(e, w, cx) {
            cx.notify();
        } else if matches!(key, "menu" | "contextmenu" | "context-menu" | "apps")
            || key == "f10" && m.shift
        {
            let position = self
                .viewport
                .as_ref()
                .map_or_else(|| w.mouse_position(), |v| v.bounds().center());
            self.open_menu(position, w, cx);
        } else if shortcut {
            match key {
                "a" => {
                    self.select(0, self.text.len());
                    cx.notify();
                }
                "c" => self.copy(false, cx),
                "v" | "x" => (),
                _ => return,
            }
        } else if m.shift && matches!(key, "left" | "right") {
            let caret = if key == "left" {
                self.text[..self.caret]
                    .grapheme_indices(true)
                    .next_back()
                    .map_or(0, |(at, _)| at)
            } else {
                self.caret
                    + self.text[self.caret..]
                        .graphemes(true)
                        .next()
                        .map_or(0, str::len)
            };
            self.select(self.anchor, caret);
            cx.notify();
        } else if let Some(view) = self.viewport.clone() {
            let mut next = view.offset();
            match key {
                "home" | "end" => {
                    let end = key == "end";
                    let page = if end { self.starts.len() - 2 } else { 0 };
                    if self.page != page {
                        self.page = page;
                        self.select(0, 0);
                    }
                    next.y = gpui::px(if end { -1e7 } else { 0. });
                }
                "pageup" => next.y += view.bounds().size.height * 0.8,
                "pagedown" => next.y -= view.bounds().size.height * 0.8,
                "up" => next.y += gpui::px(21.),
                "down" => next.y -= gpui::px(21.),
                _ => return,
            }
            view.set_offset(next);
            cx.notify();
        } else {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
    }
}
