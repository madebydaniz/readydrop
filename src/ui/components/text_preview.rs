mod actions;
use super::form;
use super::picker::ActionMenu;
pub(crate) use actions::{Selection, TextAction};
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
    menu: ActionMenu<TextAction>,
    handler: Option<actions::Handler>,
    mapped: bool,
    revision: u64,
    viewport: Option<gpui::ScrollHandle>,
    mark: Option<Range<usize>>,
    lines: Vec<usize>,
    sections: Option<(&'static str, Vec<(usize, String)>)>,
}

impl TextPreview {
    pub(crate) fn new(text: String, cx: &mut gpui::App) -> Entity<Self> {
        let starts = Self::pages(&text);
        cx.new(|cx| Self {
            text: text.into(),
            starts,
            page: 0,
            anchor: 0,
            caret: 0,
            focus: cx.focus_handle().tab_index(0),
            menu: ActionMenu::default(),
            handler: None,
            mapped: false,
            revision: 0,
            viewport: None,
            mark: None,
            lines: vec![],
            sections: None,
        })
    }
    fn pages(text: &str) -> Vec<usize> {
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
        starts
    }
    pub(crate) fn source(text: String, cx: &mut gpui::App) -> Entity<Self> {
        let entity = Self::new(text, cx);
        entity.update(cx, |v, _| {
            v.viewport = Some(Default::default());
            v.mapped = true;
            v.lines = line_starts(&v.text);
        });
        entity
    }
    pub(crate) fn update_source(
        &mut self,
        text: Option<String>,
        mark: Option<Range<usize>>,
        reveal: bool,
        mapped: bool,
        cx: &mut Context<Self>,
    ) {
        if text.is_some() || reveal || self.mapped != mapped {
            self.invalidate_actions();
        }
        self.mapped = mapped;
        if let Some(text) = text {
            self.starts = Self::pages(&text);
            self.lines = line_starts(&text);
            self.text = text.into();
            self.page = self.page.min(self.starts.len() - 2);
            self.anchor = 0;
            self.caret = 0;
        }
        if let Some(r) = &mark
            && reveal
        {
            self.page = self
                .starts
                .partition_point(|i| *i <= r.start)
                .saturating_sub(1)
                .min(self.starts.len() - 2);
            let start = self.starts[self.page];
            let line = source_rows(&self.text, start, self.starts[self.page + 1])
                .take_while(|row| row.end <= r.start)
                .count();
            self.viewport
                .as_ref()
                .unwrap()
                .scroll_to_top_of_item(line.saturating_sub(1));
        }
        if reveal {
            self.anchor = 0;
            self.caret = 0;
        }
        self.mark = mark;
        cx.notify();
    }
    pub(crate) fn annotate(&mut self, labels: Vec<(usize, String)>, unit: &'static str) {
        self.sections = Some((unit, labels));
    }
    pub(crate) fn selection(&self) -> Range<usize> {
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
        self.invalidate_actions();
        self.page = if forward {
            self.page + 1
        } else {
            self.page - 1
        };
        if let Some(viewport) = &self.viewport {
            viewport.set_offset(Default::default());
        }
        self.anchor = 0;
        self.caret = 0;
        cx.notify();
    }
}

impl Render for TextPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let pages = self.starts.len() - 1;
        let bounded = self.viewport.is_some();
        let root = form::stack()
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(Self::secondary))
            .on_key_down(cx.listener(Self::key))
            .when(bounded, |el| {
                el.size_full().min_h_0().min_w_0().overflow_hidden()
            })
            .when(pages > 1, |b| {
                b.child(
                    form::row()
                        .flex_none()
                        .when(self.page > 0, |r| {
                            r.child(form::action("ocr-previous", false, cx, |v, _, cx| {
                                v.turn(false, cx)
                            }))
                        })
                        .when_some(self.sections.as_ref(), |r, (unit, _)| {
                            r.child(form::small(crate::i18n::tr(unit)))
                        })
                        .child(form::ltr(format!("{} / {}", self.page + 1, pages)))
                        .when(self.page + 1 < pages, |r| {
                            r.child(form::action("ocr-next", false, cx, |v, _, cx| {
                                v.turn(true, cx)
                            }))
                        }),
                )
            })
            .when_some(self.viewport.as_ref(), |el, viewport| {
                el.child(self.source_page(start, end, viewport, window, cx))
            })
            .when(!bounded, |el| {
                el.child(
                    Self::selectable(div().w_full(), text, start, end - start, cx)
                        .id("text-preview"),
                )
            });
        self.menu.scope(root, window, cx, |v| &mut v.menu)
    }
}
pub(crate) fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

pub(crate) fn isolate(value: &str) -> String {
    format!("\u{2068}{value}\u{2069}")
}
// Keep a long source line addressable even when the match is far below its start.
fn source_rows(text: &str, start: usize, end: usize) -> impl Iterator<Item = Range<usize>> + '_ {
    use unicode_segmentation::UnicodeSegmentation;
    let mut at = start;
    std::iter::from_fn(move || {
        if at >= end {
            return None;
        }
        let begin = at;
        for g in text[at..end].graphemes(true).take(80) {
            at += g.len();
            if g.ends_with('\n') {
                break;
            }
        }
        Some(begin..at)
    })
}

impl TextPreview {
    fn selectable(
        span: gpui::Div,
        styled: StyledText,
        at: usize,
        len: usize,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let layout = styled.layout().clone();
        let hit = move |pos| {
            at + layout
                .index_for_position(pos)
                .unwrap_or_else(|i| i)
                .min(len)
        };
        let down = hit.clone();
        span.debug_selector(move || format!("source-row-{at}"))
            .cursor_text()
            .child(styled)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &gpui::MouseDownEvent, w, cx| {
                    w.focus(&v.focus, cx);
                    let caret = v.text.floor_char_boundary(down(e.position));
                    v.select(if e.modifiers.shift { v.anchor } else { caret }, caret);
                    cx.stop_propagation();
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(move |v, e: &gpui::MouseMoveEvent, w, cx| {
                if e.pressed_button == Some(MouseButton::Left)
                    && !(cfg!(target_os = "macos") && e.modifiers.control)
                    && v.focus.is_focused(w)
                {
                    v.select(v.anchor, v.text.floor_char_boundary(hit(e.position)));
                    cx.stop_propagation();
                    cx.notify()
                }
            }))
    }

    fn source_page(
        &self,
        start: usize,
        end: usize,
        viewport: &gpui::ScrollHandle,
        w: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        use gpui::{px, rgb};
        let palette = super::theme::Palette::window(w);
        let lines = source_rows(&self.text, start, end).map(|row| {
            let at = row.start;
            let number = self.lines.partition_point(|&i| i <= at);
            let part = self.text[row].trim_end_matches(['\n', '\r']);
            let mark = self.mark.as_ref().and_then(|r| {
                let a = r.start.max(at);
                let b = r.end.min(at + part.len());
                (a < b).then(|| a - at..b - at)
            });
            let selected = self.selection();
            let a = selected.start.max(at);
            let b = selected.end.min(at + part.len());
            let (mark, color) = if a < b {
                (Some(a - at..b - at), 0x398af35a)
            } else {
                (mark, if palette.dark { 0xe4ab375e } else { 0xffcd537c })
            };
            // Isolate each highlighted span so reordered bidi glyphs cannot extend
            // the highlight into adjacent text. Keep hit testing in source bytes.
            let rtl = unicode_bidi::BidiInfo::new(part, None)
                .paragraphs
                .first()
                .is_some_and(|p| p.level.is_rtl());
            let mut line = div().min_w_0().flex_1();
            if let Some(range) = mark {
                line = line.flex().flex_wrap().when(rtl, |l| l.flex_row_reverse());
                for (bytes, marked) in [
                    (0..range.start, false),
                    (range.clone(), true),
                    (range.end..part.len(), false),
                ] {
                    if !bytes.is_empty() {
                        let piece = &part[bytes.clone()];
                        let span = div()
                            .max_w_full()
                            .min_w_0()
                            .when(marked, |s| s.bg(rgba(color)).rounded(px(3.)));
                        line = line.child(Self::selectable(
                            span,
                            StyledText::new(piece.to_owned()),
                            at + bytes.start,
                            piece.len(),
                            cx,
                        ));
                    }
                }
            } else {
                line = Self::selectable(
                    line.w_full().when(rtl, |s| s.text_right()),
                    StyledText::new(part.to_owned()),
                    at,
                    part.len(),
                    cx,
                );
            }
            if let Some((_, labels)) = &self.sections {
                let label = labels
                    .partition_point(|(n, _)| *n < number)
                    .checked_sub(1)
                    .and_then(|i| labels.get(i));
                let title = label.filter(|(n, _)| at == start || self.lines[*n] == at);
                return div()
                    .w_full()
                    .flex_none()
                    .min_w_0()
                    .when_some(title, |el, (_, title)| {
                        el.child(
                            form::small(title.clone())
                                .pt(px(6.))
                                .text_color(rgb(palette.secondary)),
                        )
                    })
                    .child(line);
            }
            div()
                .flex()
                .flex_none()
                .min_h(px(21.))
                .w_full()
                .gap(px(14.))
                .child(
                    div()
                        .w(px(52.))
                        .flex_none()
                        .text_right()
                        .text_size(px(11.))
                        .text_color(rgb(palette.secondary))
                        .opacity(0.7)
                        .when(self.lines[number - 1] == at || at == start, |el| {
                            el.child(number.to_string())
                        }),
                )
                .child(line)
        });
        div()
            .id("review-source")
            .debug_selector(|| "review-source".into())
            .size_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(viewport)
            .line_height(px(21.))
            .text_size(px(14.))
            .pr(px(10.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| {
                    w.focus(&v.focus, cx);
                    cx.stop_propagation()
                }),
            )
            .children(lines.collect::<Vec<_>>())
    }
}
#[cfg(all(test, debug_assertions))]
impl TextPreview {
    pub(crate) fn source_state(&self) -> (&str, usize, Option<Range<usize>>) {
        (&self.text, self.page, self.mark.clone())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_rows_and_pages_cover_long_mixed_text_exactly() {
        let text = format!("{}\r\n\n{}\nend", "می‌روم ۱۲ ".repeat(520), "a".repeat(5000));
        let pages = TextPreview::pages(&text);
        let mut next = 0;
        for page in pages.windows(2) {
            for row in source_rows(&text, page[0], page[1]) {
                assert_eq!(row.start, next);
                assert!(!text[row.clone()].is_empty());
                next = row.end;
            }
        }
        assert_eq!(next, text.len());
    }
}
