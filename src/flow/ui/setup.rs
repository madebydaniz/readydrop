use super::*;
use crate::{
    onboarding::Onboarding,
    shelf::file_size,
    ui::components::tour::{Labels, Layout},
};
use ocr::models::{CATALOG, Cancellation, Languages, Manager, Model as Language, Status};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Search;
impl FieldKey for Search {}

pub(crate) type LanguagesForm = TextForm<Choice, Search>;

pub(crate) struct Choice {
    owner: gpui::WeakEntity<Onboarding>,
    first_run: bool,
    labels: Labels,
    filter: Editor,
    rows: Vec<gpui::FocusHandle>,
    initial: Languages,
    selected: Languages,
    order: Vec<&'static Language>,
    pending: Option<Downloads>,
    note: Option<&'static str>,
    generation: u64,
}

struct Downloads {
    models: Vec<&'static Language>,
    cancel: Option<Cancellation>,
    waiting: bool,
    index: usize,
}

impl Drop for Downloads {
    fn drop(&mut self) {
        if let Some(task) = self.cancel.take() {
            task.cancel();
        }
    }
}

fn current(cx: &App) -> Options {
    effective_defaults(&Defaults::default(), cx).get(Extract)
}

fn verified(selected: Languages, m: &Manager) -> Languages {
    let mut result = selected;
    for id in selected.ids() {
        if m.display_status(id) != Status::Installed {
            result.toggle(id);
        }
    }
    result
}

fn size_label(n: u64) -> String {
    let value = file_size(n).replace(' ', "\u{a0}");
    if crate::i18n::rtl() {
        format!("\u{2066}{value}\u{2069}")
    } else {
        value
    }
}

impl LanguagesForm {
    pub fn open(
        owner: gpui::WeakEntity<Onboarding>,
        first_run: bool,
        draft: Option<Languages>,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = current(cx).ocr.languages;
        let manager = cx.global::<Manager>();
        let mut selected = initial;
        for id in initial.ids() {
            if manager.removed(id) {
                selected.toggle(id);
            }
        }
        let selected = draft.unwrap_or(selected);
        let mut order: Vec<_> = CATALOG.iter().collect();
        order.sort_by_key(|m| {
            (
                !selected.contains(m.id),
                manager.display_status(m.id) != Status::Installed,
            )
        });
        Self::new(
            Choice {
                owner,
                first_run,
                initial,
                selected,
                order,
                filter: Editor::default(),
                labels: Labels::new(),
                rows: (0..CATALOG.len())
                    .map(|_| cx.focus_handle().tab_stop(true))
                    .collect(),
                pending: None,
                note: None,
                generation: 0,
            },
            cx,
        )
    }

    fn finish(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        self.generation += 1;
        let id = cx.entity_id();
        let _ = self
            .owner
            .update(cx, |v, cx| v.leave_ocr(id, self.selected, back, w, cx));
    }

    fn attached(&self, cx: &Context<Self>) -> bool {
        self.owner
            .upgrade()
            .is_some_and(|owner| owner.read(cx).owns_setup(cx.entity_id()))
    }

    fn save(&mut self, languages: Languages, w: &mut Window, cx: &mut Context<Self>) {
        if !self.attached(cx) {
            return;
        }
        let mut next = current(cx);
        let before = next.ocr.languages;
        let result = if before != self.initial {
            self.initial = before;
            Err("setup-changed")
        } else if languages.empty() {
            Err("ocr-language")
        } else {
            next.ocr.languages = languages;
            cx.global::<Manager>()
                .acquire([languages])
                .and_then(|_lease| {
                    Step::new(Extract, next).validate_options()?;
                    preferences::save_default(Extract, Some(next), languages != before, cx)
                })
        };
        match result {
            Ok(()) => {
                self.selected = languages;
                self.finish(false, w, cx);
            }
            Err(key) => {
                self.note = Some(key);
                cx.notify();
            }
        }
    }

    fn missing(&self, m: &Manager) -> Vec<&'static Language> {
        self.order
            .iter()
            .copied()
            .filter(|l| self.selected.contains(l.id) && m.display_status(l.id) != Status::Installed)
            .collect()
    }

    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.attached(cx) {
            return;
        }
        let m = cx.global::<Manager>();
        if self.pending.is_some() || self.selected.empty() || m.error {
            return;
        }
        if self.note.is_some() {
            m.invalidate();
        }
        if !m.engine() {
            m.invalidate();
            cx.notify();
            return;
        }
        let models = self.missing(m);
        if models.is_empty() {
            self.save(self.selected, w, cx);
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        self.note = None;
        self.field = None;
        self.pending = Some(Downloads {
            models,
            cancel: None,
            waiting: false,
            index: 0,
        });
        w.focus(&self.focus, cx);
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            while this
                .update_in(cx, |v, w, cx| v.advance(generation, w, cx))
                .unwrap_or(false)
            {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
            }
        })
        .detach();
    }

    fn advance(&mut self, generation: u64, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.generation != generation {
            return false;
        }
        if !self.attached(cx) {
            self.pending = None;
            return false;
        }
        let Some(queue) = self.pending.as_mut() else {
            return false;
        };
        let model = queue.models[queue.index];
        match cx.global::<Manager>().status(model.id) {
            Status::Installed => {
                queue.cancel = None;
                queue.waiting = false;
                queue.index += 1;
                if queue.index == queue.models.len() {
                    self.pending = None;
                    self.save(self.selected, w, cx);
                    return false;
                }
            }
            Status::Downloading(_) => queue.waiting = true,
            state => {
                if !queue.waiting
                    && queue.cancel.is_none()
                    && state != Status::Pending
                    && let Some(token) = preferences::start_install(model, cx)
                {
                    queue.cancel = Some(token);
                } else {
                    self.note = Some(match state {
                        Status::Pending => "model-pending",
                        Status::Failed(key) => key,
                        _ => "model-network",
                    });
                    self.pending = None;
                    self.filter = Editor::default();
                    self.field = None;
                    self.order.sort_by_key(|m| m.id != model.id);
                    self.scroll.scroll_to_item(0);
                    w.focus(&self.rows[0], cx);
                    cx.notify();
                    return false;
                }
            }
        }
        cx.notify();
        true
    }

    fn handle_key(&mut self, event: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.key(event, w, cx);
        if event.keystroke.key == "tab"
            && let Some(n) = self.rows.iter().position(|row| row.is_focused(w))
        {
            self.scroll.scroll_to_item(n);
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.pending = None;
        self.note = Some("setup-cancelled");
        cx.notify();
    }
}

impl Fields<Search> for LanguagesForm {
    const ESCAPE_BLURS_FIELD: bool = false;
    fn editor(&self, _: Search) -> &Editor {
        &self.filter
    }
    fn editor_mut(&mut self, _: Search) -> &mut Editor {
        &mut self.filter
    }
    fn on_edit(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(0);
        cx.notify();
    }
    fn editing_disabled(&self) -> bool {
        self.pending.is_some()
    }
    fn focus_order(&self, _: &App) -> Vec<Search> {
        vec![Search]
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            self.cancel(cx);
        } else if self.field.is_some() && !self.filter.to_string().is_empty() {
            self.filter = Editor::default();
            self.on_edit(cx);
        } else {
            self.finish(true, w, cx);
        }
        cx.stop_propagation();
    }
    fn submit(&mut self, _: Search, w: &mut Window, cx: &mut Context<Self>) {
        self.field = None;
        form::tab(false, w, cx);
        cx.notify();
    }
}

impl Render for LanguagesForm {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.labels.refresh();
        let size = w.viewport_size();
        let compact = Layout::compact(size);
        let layout = Layout::new(size, &self.labels);
        let colors = crate::ui::Palette::window(w);
        let manager = cx.global::<Manager>();
        let query = self.filter.to_string().trim().to_lowercase();
        let open = layout
            .setup_link(if self.first_run {
                "setup-later"
            } else {
                "setup-shelf"
            })
            .on_click(cx.listener(|v, _, w, cx| v.finish(false, w, cx)));
        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key))
            .child(layout.languages_header(colors, open))
            .child(layout.languages_heading(colors));
        let pad = px(if compact { 14. } else { 30. });
        let gap = px(if compact { 2. } else { 4. });
        if self.pending.is_none() {
            let count = crate::i18n::tour_label(
                "setup-selected",
                &[
                    ("count", self.selected.ids().count().to_string()),
                    ("total", self.order.len().to_string()),
                ],
            );
            root = root.child(
                form::line()
                    .px(pad)
                    .gap(px(10.))
                    .my(gap)
                    .flex_none()
                    .child(self.input("model-search", Search, cx))
                    .child(layout.language_note(colors, count, false)),
            );
        }
        let mut body = form::scroll("setup-cards", &self.scroll)
            .flex()
            .flex_col()
            .px(pad);
        let missing = self.missing(manager);
        let installed = verified(self.selected, manager);
        let total = missing.iter().map(|m| m.network_bytes()).sum::<u64>();
        let ready = manager.readiness(cx);
        let error = if ready == Some(false) {
            Some("ocr-runtime")
        } else if manager.error {
            Some("flow-store-error")
        } else if self.selected.empty() {
            Some("ocr-language")
        } else {
            self.note
        };
        let mut note = if let Some(key) = error {
            let text = tr(if key == "model-storage" {
                "setup-storage"
            } else {
                key
            });
            if total > 0 && key == "setup-cancelled" {
                if compact {
                    format!("{text}\n{}", size_label(total))
                } else {
                    format!("{text} · {}", size_label(total))
                }
            } else {
                text
            }
        } else {
            let privacy = tr(if compact {
                "setup-local"
            } else {
                "setup-private"
            });
            if total > 0 {
                format!("{privacy} · {}", size_label(total))
            } else {
                privacy
            }
        };
        if let Some(queue) = &self.pending {
            let item = queue.models[queue.index];
            let bytes = match manager.display_status(item.id) {
                Status::Downloading(n) => n,
                _ => 0,
            };
            let downloaded = queue.models[..queue.index]
                .iter()
                .map(|m| m.network_bytes())
                .sum::<u64>()
                + bytes;
            let total = queue.models.iter().map(|m| m.network_bytes()).sum();
            note = if total == 0 {
                item.name.to_owned()
            } else {
                format!(
                    "{} · {} / {}",
                    item.name,
                    size_label(downloaded),
                    size_label(total)
                )
            };
            body = body.child(
                div()
                    .flex()
                    .size_full()
                    .justify_center()
                    .items_center()
                    .child(layout.language_note(colors, tr("setup-downloading"), false)),
            );
        } else {
            let cards: Vec<_> = self
                .order
                .iter()
                .copied()
                .filter(|model| preferences::matches_language(model, &query))
                .enumerate()
                .map(|(index, model)| {
                    let id = model.id;
                    let status = match manager.display_status(id) {
                        Status::Installed => tr("setup-installed"),
                        Status::Pending => tr("model-pending"),
                        Status::Failed(_) if model.bundled() => tr("setup-retry"),
                        _ if model.bundled() => tr("model-reinstall"),
                        Status::Failed(_) => {
                            format!("{} · {}", tr("setup-retry"), size_label(model.download))
                        }
                        Status::Downloading(n) => {
                            format!("{} / {}", size_label(n), size_label(model.download))
                        }
                        _ => format!("{} · {}", tr("setup-available"), size_label(model.download)),
                    };
                    layout
                        .language(
                            colors,
                            id,
                            model.name,
                            status,
                            self.selected.contains(id),
                            &self.rows[index],
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.pending.is_none() {
                                v.selected.toggle(id);
                                let entity = cx.entity_id();
                                let _ = v.owner.update(cx, |owner, cx| {
                                    owner.selection(entity, v.selected, w, cx)
                                });
                                v.note = None;
                                cx.notify();
                            }
                        }))
                })
                .collect();
            body = if cards.is_empty() {
                body.child(form::small(tr("model-no-matches")))
            } else {
                body.children(cards)
            };
        }
        let available =
            (self.note.is_some() && !installed.empty() && total > 0 && self.pending.is_none())
                .then(|| {
                    layout
                        .setup_action("setup-use", false, true)
                        .on_click(cx.listener(move |v, _, w, cx| v.save(installed, w, cx)))
                });
        let save = if self.pending.is_some() {
            layout
                .setup_action("setup-cancel", false, true)
                .on_click(cx.listener(|v, _, _, cx| v.cancel(cx)))
        } else {
            layout
                .setup_action(
                    if missing.is_empty() {
                        "setup-save"
                    } else if self.note.is_some() {
                        "setup-retry"
                    } else if total == 0 {
                        "setup-save"
                    } else {
                        "setup-download"
                    },
                    true,
                    self.pending.is_none()
                        && ready == Some(true)
                        && !manager.error
                        && !self.selected.empty(),
                )
                .on_click(cx.listener(|v, _, w, cx| v.apply(w, cx)))
        };
        let back = layout
            .setup_action(
                if self.first_run {
                    "setup-back"
                } else {
                    "setup-later"
                },
                false,
                true,
            )
            .on_click(cx.listener(|v, _, w, cx| v.finish(true, w, cx)));
        root.child(body)
            .child(
                form::line()
                    .flex_none()
                    .justify_center()
                    .gap(px(8.))
                    .px(pad)
                    .py(gap)
                    .child(
                        layout
                            .language_note(
                                colors,
                                note,
                                error.is_some_and(|k| k != "setup-cancelled"),
                            )
                            .min_w_0(),
                    )
                    .children(available),
            )
            .child(layout.setup_footer(back, save))
    }
}

#[cfg(all(test, debug_assertions))]
impl LanguagesForm {
    pub(crate) fn check_immediate_retry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let french = CATALOG.iter().find(|m| m.id == "fra").unwrap();
        let m = cx.global::<Manager>().clone();
        let hold = |v: &mut Self| {
            let task = m.begin(french).unwrap();
            v.pending = Some(Downloads {
                models: vec![french],
                index: 0,
                waiting: false,
                cancel: Some(task.cancellation()),
            });
            task
        };
        let old = hold(self);
        let stale = self.generation;
        assert!(self.advance(stale, w, cx));
        self.cancel(cx);
        let next = hold(self);
        self.note = None;
        old.run();
        assert!(!self.advance(stale, w, cx));
        assert!(self.advance(self.generation, w, cx));
        assert!(self.note.is_none() && self.pending.is_some());
        assert_eq!(m.status("fra"), Status::Downloading(0));
        assert!(self.selected.contains("fra"));
        self.cancel(cx);
        next.run();
        assert_eq!(m.status("fra"), Status::Missing);
        assert!(current(cx).ocr.languages == self.initial);

        let failed = hold(self);
        failed.fail_storage();
        assert!(!self.advance(self.generation, w, cx));
        assert_eq!(self.note, Some("model-storage"));
        assert!(self.rows[0].is_focused(w));
        assert_eq!(self.order[0].id, "fra");
        assert!(self.selected.contains("fra"));
        assert!(current(cx).ocr.languages == self.initial);
    }
}
