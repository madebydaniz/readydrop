use super::form;
use gpui::{
    ClipboardItem, Context, Entity, FocusHandle, HighlightStyle, MouseButton, Render, SharedString,
    StyledText, Window, div, prelude::*, rgba,
};
use std::ops::Range;

pub(crate) struct TextPreview {
    text: SharedString,
    starts: Vec<usize>,
    page: usize,
    anchor: usize,
    caret: usize,
    focus: FocusHandle,
}

impl TextPreview {
    pub(crate) fn new(text: String, cx: &mut gpui::App) -> Entity<Self> {
        let mut starts = vec![0];
        let mut i = 0;
        while text.len() - i > 4096 {
            let end = text.floor_char_boundary(i + 4096);
            i = text[i..end]
                .rfind('\n')
                .filter(|&j| j > 2048)
                .map_or(end, |j| i + j + 1);
            starts.push(i)
        }
        starts.push(text.len());
        cx.new(|cx| Self {
            text: text.into(),
            starts,
            page: 0,
            anchor: 0,
            caret: 0,
            focus: cx.focus_handle(),
        })
    }
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    pub(crate) fn copy(&self, all: bool, cx: &mut gpui::App) {
        let text = if all {
            self.text.as_ref()
        } else {
            &self.text[self.selection()]
        };
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
    }
    fn turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.page = if forward {
            self.page + 1
        } else {
            self.page - 1
        };
        self.anchor = 0;
        self.caret = 0;
        cx.notify();
    }
}

impl Render for TextPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let start = self.starts[self.page];
        let end = self.starts[self.page + 1];
        let range = self.selection();
        let selection =
            (range.start.clamp(start, end) - start)..(range.end.clamp(start, end) - start);
        let text = StyledText::new(self.text[start..end].to_owned()).with_highlights(
            (!selection.is_empty()).then_some((
                selection,
                HighlightStyle {
                    background_color: Some(rgba(0x398af35a).into()),
                    ..Default::default()
                },
            )),
        );
        let layout = text.layout().clone();
        let hit = move |pos| {
            start
                + layout
                    .index_for_position(pos)
                    .unwrap_or_else(|i| i)
                    .min(end - start)
        };
        let down = hit.clone();
        let pages = self.starts.len() - 1;
        form::stack()
            .when(pages > 1, |b| {
                b.child(
                    form::row()
                        .when(self.page > 0, |r| {
                            r.child(form::action("ocr-previous", false, cx, |v, _, cx| {
                                v.turn(false, cx)
                            }))
                        })
                        .child(format!("{} / {}", self.page + 1, pages))
                        .when(self.page + 1 < pages, |r| {
                            r.child(form::action("ocr-next", false, cx, |v, _, cx| {
                                v.turn(true, cx)
                            }))
                        }),
                )
            })
            .child(
                div()
                    .id("text-preview")
                    .track_focus(&self.focus)
                    .w_full()
                    .cursor_text()
                    .child(text)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &gpui::MouseDownEvent, w, cx| {
                            w.focus(&v.focus, cx);
                            v.caret = v.text.floor_char_boundary(down(e.position));
                            if !e.modifiers.shift {
                                v.anchor = v.caret;
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |v, e: &gpui::MouseMoveEvent, w, cx| {
                        if e.dragging() && v.focus.is_focused(w) {
                            v.caret = v.text.floor_char_boundary(hit(e.position));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_key_down(cx.listener(|v, e: &gpui::KeyDownEvent, _, cx| {
                        let k = &e.keystroke;
                        if k.modifiers.platform || k.modifiers.control {
                            match k.key.as_str() {
                                "a" => {
                                    v.anchor = 0;
                                    v.caret = v.text.len();
                                    cx.notify();
                                }
                                "c" => v.copy(false, cx),
                                _ => return,
                            }
                            cx.stop_propagation();
                        }
                    })),
            )
    }
}
