use super::*;
use crate::ui::components::button;

impl Panel {
    pub(super) fn setup(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = &cx.global::<Store>().library.privacy;
        let places = self
            .pickers
            .field("quick-show", self.show, &quick::PLACES, cx, |v, t| {
                if v.show != t && v.note == Some("flow-write") {
                    v.note = None;
                }
                v.show = t
            });
        form::stack()
            .child(
                row().justify_between().child(small(tr("red-local"))).child(
                    button::details_button("red-output-details")
                        .on_click(cx.listener(|v, _, w, cx| v.open_help(false, w, cx))),
                ),
            )
            .child(form::checklist(
                "red-bulk",
                CATEGORIES,
                self.overrides.unwrap_or(prefs.enabled),
                cx,
                |v, flags, cx| {
                    v.overrides = Some(flags);
                    cx.notify()
                },
            ))
            .child(self.setup_matches(dark, cx))
            .child(
                section()
                    .child(form::wide_picker("quick-show", places))
                    .when(self.show.save_row(false), |el| {
                        el.child(divider()).child(quick::save_in(
                            self.folder.as_deref(),
                            true,
                            cx,
                            |v, _, cx| {
                                v.folder = None;
                                cx.notify()
                            },
                            Self::choose,
                        ))
                    }),
            )
            .when_some(self.note, |s, key| s.child(form::validation(tr(key))))
    }

    pub(super) fn size(&self, _: &App) -> gpui::Size<gpui::Pixels> {
        // Only the first frame needs an estimate. ShelfWindow applies the display's work area.
        let checklist =
            4. + crate::ui::components::selection::HEIGHT + 34. * CATEGORIES.len() as f32;
        let initial =
            form::INLINE_CHROME + 22. + checklist + 72. + 44. + form::WIDE_PICKER_EXTRA + 3. * 10.;
        gpui::size(px(408.), px(self.setup_height.unwrap_or(initial)))
    }

    pub(super) fn measure_setup(&self, body: Div, cx: &Context<Self>) -> Div {
        let panel = cx.weak_entity();
        let previous = self.setup_height;
        form::measured_body(body, move |height, cx| {
            if previous != Some(height) {
                let panel = panel.clone();
                cx.defer(move |cx| {
                    let _ = panel.update(cx, |v, cx| {
                        if v.page == Page::Setup && v.setup_height != Some(height) {
                            v.setup_height = Some(height);
                            cx.notify();
                        }
                    });
                });
            }
        })
    }

    pub(super) fn reveal_setup_error(&self) {
        if self.scroll.max_offset().y > px(0.) {
            self.scroll.scroll_to_bottom();
        }
    }

    pub(super) fn open_help(&mut self, regex: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.field = None;
        self.help_open = !regex;
        self.matches.help = regex;
        self.matches.help_scroll.set_offset(Default::default());
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn close_help(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.help_open = false;
        self.matches.help = false;
        cx.notify();
    }

    fn output_details(&self) -> Div {
        let text = self.sources.iter().any(|s| redact::text_file(&s.path));
        let markdown = self
            .sources
            .iter()
            .any(|s| redact::text_file(&s.path) && !redact::plain_file(&s.path));
        let mut body = form::stack();
        for (included, key) in [
            (self.has_pdf, "red-pdf-policy"),
            (self.has_book, "red-sheet-policy"),
            (self.has_word, "red-word-policy"),
            (self.has_image, "red-policy"),
            (text, "red-text-policy"),
            (markdown, "red-assets"),
        ] {
            if included {
                body = body.child(
                    div()
                        .debug_selector(move || key.into())
                        .child(hint(tr(key))),
                );
            }
        }
        body.child(divider())
            .child(hint(tr("red-review-note")))
            .child(hint(tr("red-manual-note")))
    }

    pub(super) fn setup_help(&self, root: Div, w: &Window, cx: &Context<Self>) -> gpui::AnyElement {
        let (key, body) = if self.help_open {
            ("red-output-details", self.output_details())
        } else if self.matches.help {
            (
                "red-regex-help",
                self.pattern_help(self.has_word, self.has_book),
            )
        } else {
            return root.into_any_element();
        };
        form::help_popover(
            root,
            [key, "red-close"],
            body,
            &self.matches.help_scroll,
            w,
            cx,
            Self::close_help,
        )
        .into_any_element()
    }
}
