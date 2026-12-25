use super::*;
use crate::{
    i18n::counted,
    ui::components::{button, navigation},
};
use redact::pattern::{Counts, Input, Matches, Query};
use std::sync::atomic::AtomicBool;

#[derive(Default)]
pub(super) struct Search {
    pub(super) mode: SearchMode,
    pub(super) help: bool,
    pub(super) show_scan_counts: bool,
    pub(super) help_scroll: gpui::ScrollHandle,
    pub(super) feedback: Option<Result<Counts>>,
    pending: Option<Arc<AtomicBool>>,
    #[cfg(test)]
    pub(super) gate: Option<async_channel::Receiver<()>>,
}

impl Search {
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    fn finish(&mut self, token: &Arc<AtomicBool>) -> bool {
        if !self.pending.as_ref().is_some_and(|p| Arc::ptr_eq(p, token)) {
            return false;
        }
        self.pending = None;
        true
    }

    pub(super) fn clear(&mut self) {
        if let Some(cancel) = self.pending.take() {
            cancel.store(true, Relaxed);
        }
        self.help = false;
        self.feedback = None;
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.clear()
    }
}

struct Request {
    file: usize,
    page: usize,
    stamp: Stamp,
    mode: SearchMode,
    pattern: String,
    cancel: Arc<AtomicBool>,
}

impl Panel {
    pub(super) fn mutation_pending(&self) -> bool {
        self.pending_mark.is_some() || self.matches.pending()
    }

    fn set_mode(&mut self, mode: SearchMode, cx: &mut Context<Self>) {
        if self.matches.mode != mode {
            self.matches.clear();
            self.matches.show_scan_counts = false;
            self.matches.mode = mode;
            self.note = None;
            cx.notify();
        }
    }

    pub(super) fn prepare_pattern(
        &mut self,
        guard: Arc<crate::updates::Work>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        self.matches.clear();
        let token = Arc::default();
        self.matches.pending = Some(Arc::clone(&token));
        let pattern = self.query.to_string();
        let work = cx.background_spawn(async move {
            let result = Query::compile(SearchMode::Regex, &pattern);
            (pattern, result)
        });
        cx.spawn_in(w, async move |this, cx| {
            let (pattern, result) = work.await;
            let _ = this.update_in(cx, |panel, w, cx| {
                if !panel.matches.finish(&token) {
                    return;
                }
                cx.notify();
                if panel.page != Page::Setup
                    || panel.matches.mode != SearchMode::Regex
                    || *panel.query != pattern
                {
                    return;
                }
                match result {
                    Ok(query) => {
                        panel.batch.as_mut().unwrap().query = query;
                        panel.scan(guard, w, cx);
                    }
                    Err(error) => {
                        panel.batch = None;
                        panel.matches.feedback = Some(Err(error));
                        panel.reveal_setup_error();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Review || self.applying {
            return;
        }

        self.matches.clear();
        self.matches.show_scan_counts = false;
        self.note = None;
        cx.notify();
        let file = self.active;
        let Some(doc) = self.document() else { return };
        if self.query.is_empty()
            || (self.matches.mode == SearchMode::Plain && self.query.trim().is_empty())
            || self.batch.as_ref().unwrap().files[file].output.is_some()
        {
            return;
        }
        let input = match Input::snapshot(doc) {
            Ok(input) => input,
            Err(error) => {
                self.matches.feedback = Some(Err(error));
                return;
            }
        };
        let request = Request {
            file,
            page: self.locations[file].page,
            stamp: doc.stamp.clone(),
            pattern: self.query.to_string(),
            mode: self.matches.mode,
            cancel: Arc::default(),
        };
        self.matches.pending = Some(request.cancel.clone());
        let path = self.sources[file].path.clone();
        #[cfg(test)]
        let gate = self.matches.gate.take();
        let work = cx.background_spawn(async move {
            #[cfg(test)]
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            let result = Query::compile(request.mode, &request.pattern)
                .and_then(|query| input.find(&query, &request.cancel))
                .and_then(|hits| {
                    request.stamp.checked(&path).map_err(|_| CHANGED)?;
                    Ok(hits)
                });
            (request, result)
        });
        cx.spawn_in(w, async move |this, cx| {
            let (request, result) = work.await;
            let _ = this.update_in(cx, |panel, _, cx| panel.finish_pattern(request, result, cx));
        })
        .detach();
    }

    fn finish_pattern(
        &mut self,
        request: Request,
        result: Result<Matches>,
        cx: &mut Context<Self>,
    ) {
        let m = &mut self.model;
        if !m.matches.finish(&request.cancel) {
            return;
        }
        cx.notify();
        if m.page != Page::Review
            || m.applying
            || m.matches.mode != request.mode
            || *m.query != request.pattern
            || m.active != request.file
            || m.locations[m.active].page != request.page
        {
            return;
        }
        let Some(file) = m.batch.as_mut().and_then(|b| b.files.get_mut(request.file)) else {
            return;
        };
        let Some(doc) = file.pages[request.page].as_mut() else {
            return;
        };
        if doc.stamp != request.stamp || file.output.is_some() {
            return;
        }
        if matches!(result, Err(CHANGED)) {
            file.invalidate(CHANGED);
            m.locations[m.active] = FileView::default();
            self.reset();
            return;
        }
        let id = doc.hits.len();
        let outcome = result.and_then(|matches| matches.append(doc));
        let added = outcome.as_ref().is_ok_and(|counts| counts.added > 0);
        if let Ok(counts) = &outcome
            && request.mode == SearchMode::Plain
        {
            if counts.matched == 0 {
                m.note = Some("red-not-found");
            } else {
                m.query.clear();
                if counts.added == 0 {
                    m.note = Some("red-duplicate");
                }
            }
        }
        m.matches.feedback = Some(outcome);
        if added {
            // Revealing a row clears the selection being verified by a concurrent Mark.
            if m.pending_mark.is_some() {
                self.mark(false, false, cx);
            } else {
                m.locations[m.active]
                    .scroll
                    .scroll_to_item(id, gpui::ScrollStrategy::Center);
                self.locate(id, cx);
            }
        }
    }

    pub(super) fn pattern_help(&self, word: bool, book: bool) -> Div {
        form::stack()
            .child(hint(tr("red-regex-guide")))
            .child(small(ltr(r"[\w.+-]+@example\.org\b".into())))
            .child(small(ltr(r"CASE-(\d{4})".into())))
            .when(book, |v| v.child(hint(tr("red-sheet-anchors"))))
            .when(word || !book, |v| {
                v.child(hint(tr(if word {
                    "red-regex-docx"
                } else {
                    "red-regex-scope"
                })))
            })
    }

    fn mode_controls(&self, dark: bool, cx: &Context<Self>) -> Div {
        row()
            .justify_between()
            .child(navigation::segments(
                [
                    ("red-plain", SearchMode::Plain),
                    ("red-regex", SearchMode::Regex),
                ],
                self.matches.mode,
                true,
                dark,
                cx,
                Self::set_mode,
            ))
            .when(self.matches.mode == SearchMode::Regex, |bar| {
                bar.child(button::info_button("red-regex-help").on_click(cx.listener(
                    |v, _, w, cx| {
                        if v.page == Page::Setup {
                            v.open_help(true, w, cx);
                        } else {
                            v.matches.help ^= true;
                            cx.notify();
                        }
                    },
                )))
            })
    }

    pub(super) fn setup_matches(&self, dark: bool, cx: &Context<Self>) -> Div {
        let key = if self.matches.mode == SearchMode::Regex {
            "red-regex-optional"
        } else {
            "red-phrase"
        };
        let row =
            form::field_row(key).child(div().w(px(182.)).child(self.input(key, Field::Search, cx)));
        self.feedback(
            form::stack()
                .gap(px(5.))
                .child(self.mode_controls(dark, cx))
                .child(row),
        )
    }

    pub(super) fn match_controls(&self, doc: &Review, dark: bool, cx: &Context<Self>) -> Div {
        let regex = self.matches.mode == SearchMode::Regex;
        let key = if regex {
            "red-regex-pattern"
        } else if doc.book.is_some() {
            "red-sheet-add"
        } else if doc.word.is_some() {
            "red-word-add"
        } else if self.batch.as_ref().unwrap().files[self.active].pdf {
            "red-add-page"
        } else {
            "red-add-file"
        };
        let controls = form::stack()
            .flex_none()
            .gap(px(5.))
            .child(self.mode_controls(dark, cx))
            .child(
                row()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(self.input(key, Field::AddMatches, cx)),
                    )
                    .child(action("red-find", false, cx, Self::search)),
            );
        self.feedback(controls)
    }

    fn feedback(&self, mut controls: Div) -> Div {
        if let Some(outcome) = &self.matches.feedback {
            controls = match outcome {
                Err(key) => controls
                    .child(form::validation(tr(key)).debug_selector(|| "red-regex-error".into())),
                Ok(n) => controls.child(hint(
                    [
                        counted("red-regex-found", n.matched),
                        counted("red-regex-added", n.added),
                        counted("red-regex-duplicates", n.duplicates),
                    ]
                    .join(" · "),
                )),
            };
        }
        controls
    }
}
