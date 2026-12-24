use super::*;
use crate::{
    shelf::Source,
    ui::components::{button::secondary, region::Regions, text_preview::TextPreview},
};
use form::{divider, hint, section};
use redact::{Batch, CATEGORIES, CUSTOM, MANUAL, Review};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Search,
}
impl FieldKey for Field {
    fn left_aligned(self) -> bool {
        true
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Setup,
    Review,
    Done,
}

type Panel = TextForm<Model, Field>;
struct Model {
    sources: Vec<Source>,
    shelf: Defaults,
    overrides: Option<redact::Flags>,
    show: Show,
    folder: Option<PathBuf>,
    picker: Option<gpui::Task<()>>,
    query: Editor,
    batch: Option<Batch>,
    progress: Arc<Progress>,
    task: Option<gpui::Task<()>>,
    applying: bool,
    page: Page,
    active: usize,
    after: bool,
    note: Option<&'static str>,
    image: Option<Regions>,
    text: Option<gpui::Entity<TextPreview>>,
    new_shelf: Uuid,
    _settings: gpui::Subscription,
}
impl Drop for Model {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Relaxed)
    }
}
pub(crate) fn open(view: &ShelfWindow, w: &Window, cx: &mut Context<ShelfWindow>) {
    let selected = view.shelf.has_selection();
    let sources: Vec<_> = view
        .shelf
        .items
        .iter()
        .filter(|i| (!selected || i.selected) && i.redactable())
        .map(|i| i.source())
        .collect();
    if sources.is_empty() {
        return;
    }
    let shelf = view.media.clone();
    ShelfWindow::inline(w, cx, Panel::size, move |w, cx| {
        let panel = Panel::new(
            Model {
                sources,
                shelf,
                overrides: None,
                show: Show::Current,
                folder: None,
                picker: None,
                query: Editor::default(),
                batch: None,
                progress: Default::default(),
                task: None,
                applying: false,
                page: Page::Setup,
                active: 0,
                after: false,
                note: None,
                image: None,
                text: None,
                new_shelf: Uuid::new_v4(),
                _settings: cx.observe_global::<Store>(|_, cx| cx.notify()),
            },
            cx,
        );
        w.focus(&panel.focus, cx);
        panel
    });
}
impl Fields<Field> for Panel {
    fn editor(&self, _: Field) -> &Editor {
        &self.query
    }
    fn editor_mut(&mut self, _: Field) -> &mut Editor {
        &mut self.query
    }
    fn focus_order(&self, _: &App) -> Vec<Field> {
        if self.editing_disabled() {
            vec![]
        } else {
            vec![Field::Search]
        }
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.back(w, cx)
    }
    fn submit(&mut self, _: Field, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Setup {
            self.run(false, w, cx)
        } else {
            self.search(w, cx)
        }
    }
    fn editing_disabled(&self) -> bool {
        self.task.is_some() || self.page == Page::Done
    }
    fn on_edit(&mut self, _: &mut Context<Self>) {
        self.note = None
    }
}

impl Panel {
    fn size(&self, _: &App) -> gpui::Size<gpui::Pixels> {
        gpui::size(px(408.), px(526.))
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.task.is_some() {
            self.progress.cancel.store(true, Relaxed)
        } else if self.page == Page::Review
            && !self
                .batch
                .as_ref()
                .unwrap()
                .files
                .iter()
                .any(|e| e.output.is_some())
        {
            self.batch = None;
            self.page = Page::Setup;
            self.reset();
        } else if let Some(view) = w.root::<ShelfWindow>().flatten() {
            view.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
        cx.notify()
    }
    fn reset(&mut self) {
        self.note = None;
        self.field = None;
        self.cancel_drag();
        self.scroll.set_offset(Default::default());
        self.image = None;
        self.text = None;
        self.after = false;
    }
    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let response = crate::transfer::choose_folder(w, cx, "arc-destination");
        self.picker = Some(cx.spawn(async move |this, cx| {
            let result = response.await;
            let _ = this.update(cx, |v, cx| {
                v.picker = None;
                match result {
                    Ok(Some(path)) => {
                        v.folder = Some(path);
                        v.note = None
                    }
                    Err(_) => v.note = Some("flow-write"),
                    _ => (),
                }
                cx.notify()
            });
        }))
    }
    fn ready(&self) -> bool {
        self.picker.is_none() && (!self.show.save_row(false) || self.folder.is_some())
    }
    fn run(&mut self, apply: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.task.is_some() || !self.ready() {
            return;
        }
        let Some(guard) = crate::updates::work(cx) else {
            return;
        };
        if self.page == Page::Setup {
            let store = cx.global::<Store>();
            let mut prefs = store.library.privacy.clone();
            if let Some(flags) = self.overrides {
                prefs.enabled = flags
            }
            if !prefs.valid() {
                self.note = Some("red-invalid");
                cx.notify();
                return;
            }
            let results = store.results();
            let dest = self
                .show
                .delivery(self.folder.as_deref(), false, Some(&results), false);
            self.batch = Some(Batch::new(
                self.sources.clone(),
                prefs,
                effective_defaults(&self.shelf, cx).get(Extract).ocr,
                self.query.to_string(),
                results,
                dest,
            ));
        }
        let Some(mut batch) = self.batch.take() else {
            return;
        };
        if apply && !batch.can_apply() {
            self.batch = Some(batch);
            return;
        }
        let prior: HashSet<_> = batch
            .files
            .iter()
            .filter_map(|e| e.output.as_ref().map(|(p, _)| p.clone()))
            .collect();
        let models = if !apply
            && (batch.preferences.enabled.contains(&true) || !batch.query.trim().is_empty())
        {
            cx.try_global::<ocr::models::Manager>()
                .map(|m| m.acquire([batch.settings.languages]))
                .transpose()
        } else {
            Ok(None)
        };
        self.reset();
        self.applying = apply;
        let progress = Arc::new(Progress::default());
        self.progress = progress.clone();
        let work = cx.background_spawn(async move {
            if apply {
                batch.apply(&progress)
            } else {
                batch.scan(
                    &progress,
                    models
                        .as_ref()
                        .map(|lease| lease.as_ref().map(|l| l.directory()))
                        .map_err(|s| *s),
                )
            }
            (batch, guard)
        });
        self.task = Some(cx.spawn_in(w, async move |this, cx| {
            let (batch, _guard) = work.await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.task = None;
                let cancelled = v.progress.cancel.load(Relaxed);
                if apply && let Some(view) = w.root::<ShelfWindow>().flatten() {
                    let files = batch
                        .files
                        .iter()
                        .filter_map(|e| {
                            let (path, bytes) = e.output.as_ref()?;
                            if prior.contains(path) {
                                return None;
                            }
                            Some(present::Publication {
                                source: Some((
                                    e.source.path.clone(),
                                    e.review.as_ref()?.stamp.identity.clone(),
                                )),
                                path: path.clone(),
                                bytes: *bytes,
                            })
                        })
                        .collect();
                    let results = present::Results {
                        files,
                        prior: prior.into_iter().collect(),
                        new_shelf: Some(v.new_shelf),
                        in_place: false,
                    };
                    view.update(cx, |view, cx| results.publish(v.show, view, w, cx))
                }
                v.page = if apply || cancelled {
                    Page::Done
                } else {
                    Page::Review
                };
                let active = batch
                    .files
                    .iter()
                    .position(|f| f.output.is_none())
                    .unwrap_or_default();
                v.batch = Some(batch);
                if !apply {
                    v.query = Editor::default()
                }
                if v.page == Page::Review {
                    v.visit(active, cx);
                    if option_env!("RD_UPDATER_TEST_PROFILE").is_some()
                        && std::env::args_os().any(|a| a == "--qa-redaction")
                    {
                        eprintln!(
                            "Redaction scan {} suggestions",
                            v.document().map_or(0, |d| d.hits.len())
                        );
                    }
                }
                if cancelled {
                    v.note = Some("flow-stopped")
                }
                cx.notify()
            });
        }));
        cx.notify()
    }
    fn document(&self) -> Option<&Review> {
        self.batch.as_ref()?.files[self.active].review.as_ref()
    }
    fn doc_mut(&mut self) -> &mut Review {
        let i = self.active;
        let doc = self.batch.as_mut().unwrap().files[i]
            .review
            .as_mut()
            .unwrap();
        doc.reviewed = false;
        doc
    }
    fn visit(&mut self, i: usize, cx: &mut Context<Self>) {
        self.reset();
        self.active = i;
        self.image = self
            .document()
            .and_then(|d| d.picture.as_ref())
            .map(|pic| Regions::new(&pic.preview, pic.size));
        self.refresh_text(cx);
        cx.notify()
    }
    fn refresh_text(&mut self, cx: &mut Context<Self>) {
        self.text = self.document().filter(|d| d.picture.is_none()).map(|doc| {
            TextPreview::new(
                if self.after {
                    doc.after(&self.batch.as_ref().unwrap().preferences.marker)
                } else {
                    doc.text.clone()
                },
                cx,
            )
        });
        cx.notify()
    }
    fn search(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Review || self.document().is_none() {
            return;
        }
        let phrase = self.query.to_string();
        self.note = match self.doc_mut().search(&phrase) {
            Ok(0) => Some("red-none"),
            Ok(_) => None,
            Err(err) => Some(err),
        };
        self.refresh_text(cx)
    }
    fn setup(&self, cx: &Context<Self>) -> Div {
        let prefs = &cx.global::<Store>().library.privacy;
        let places = self
            .pickers
            .field("quick-show", self.show, &quick::PLACES, cx, |v, t| {
                v.show = t
            });
        form::stack()
            .child(hint(tr("red-review-note")))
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
            .child(
                form::field_row("red-phrase").child(div().w(px(182.)).child(self.input(
                    "red-phrase",
                    Field::Search,
                    cx,
                ))),
            )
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
            .child(hint(tr("red-manual-note")))
    }
    fn review(&self, cx: &Context<Self>) -> Div {
        let batch = self.batch.as_ref().unwrap();
        let i = self.active;
        let file = &batch.files[i];
        let mut body = form::stack().child(
            row()
                .when(i > 0, |r| {
                    r.child(action("red-prev", false, cx, move |v, _, cx| {
                        v.visit(i - 1, cx)
                    }))
                })
                .child(
                    label(ltr(file
                        .source
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string()))
                    .truncate()
                    .flex_1(),
                )
                .when(i + 1 < batch.files.len(), |r| {
                    r.child(action("red-next", false, cx, move |v, _, cx| {
                        v.visit(i + 1, cx)
                    }))
                }),
        );
        if file.output.is_some() {
            return body.child(small(tr("red-created")));
        }
        let Some(doc) = file.review.as_ref() else {
            return body
                .child(form::validation(tr(file.error.unwrap_or(INVALID))))
                .child(hint(tr("red-manual-note")));
        };
        body = body.child(
            row()
                .child(action("video-before", !self.after, cx, |v, _, cx| {
                    v.after = false;
                    v.refresh_text(cx)
                }))
                .child(action("video-after", self.after, cx, |v, _, cx| {
                    v.after = true;
                    v.refresh_text(cx)
                }))
                .when_some(self.image.as_ref(), |r, img| {
                    r.child(label(format!("{}×", img.zoom))).child(action(
                        "red-zoom",
                        false,
                        cx,
                        |v, _, cx| {
                            if let Some(img) = &mut v.image {
                                img.zoom = if img.zoom == 4 { 1 } else { img.zoom * 2 }
                            }
                            cx.notify()
                        },
                    ))
                }),
        );
        if let Some(img) = &self.image {
            let weak = cx.weak_entity();
            let regions = doc
                .hits
                .iter()
                .enumerate()
                .filter(|(_, h)| h.selected)
                .flat_map(|(id, h)| {
                    h.boxes
                        .iter()
                        .map(move |&b| (b, (h.category == MANUAL).then_some(id)))
                })
                .collect();
            body = body
                .child(img.view(regions, self.after, move |id, b, cx| {
                    weak.update(cx, |v, cx| {
                        if v.active != i || v.page != Page::Review || v.task.is_some() {
                            return None;
                        }
                        let doc = v.doc_mut();
                        let index = if let Some(index) = id {
                            let h = doc.hits.get_mut(index)?;
                            if h.category != MANUAL {
                                return None;
                            }
                            h.boxes[0] = b;
                            index
                        } else {
                            if let Err(e) = doc.manual(b) {
                                v.note = Some(e);
                                cx.notify();
                                return None;
                            }
                            doc.hits.len() - 1
                        };
                        cx.notify();
                        Some(index)
                    })
                    .ok()
                    .flatten()
                }))
                .child(hint(tr("red-drag")));
        } else if let Some(text) = &self.text {
            body = body
                .child(div().h(px(154.)).flex_none().child(text.clone()))
                .child(hint(tr("red-assets")))
        }
        let manual_only = self.image.is_some()
            && !batch.preferences.enabled.contains(&true)
            && batch.query.trim().is_empty();
        if !manual_only {
            body = body.child(small(tr("red-phrase"))).child(
                row()
                    .child(div().flex_1().min_w_0().child(self.input(
                        "red-phrase",
                        Field::Search,
                        cx,
                    )))
                    .child(action("red-find", false, cx, Self::search)),
            )
        }
        if doc.hits.is_empty() {
            body = body.child(hint(tr("red-none")))
        } else {
            body = body.child(
                form::Selection::new(doc.selected(), doc.hits.len()).controls(
                    "red-hits",
                    cx,
                    |v, on, cx| {
                        for h in &mut v.doc_mut().hits {
                            h.selected = on
                        }
                        v.refresh_text(cx)
                    },
                ),
            );
            let mut list = section();
            let mut last = None;
            for (id, h) in doc.hits.iter().enumerate() {
                if last != Some(h.category) {
                    last = Some(h.category);
                    list = list.child(small(tr(match h.category {
                        MANUAL => "red-manual",
                        CUSTOM => "red-custom",
                        k => CATEGORIES[k],
                    })))
                }
                let title = if h.category == MANUAL {
                    let [x, y, a, b] = h.boxes[0];
                    format!("{x}, {y} · {} × {}", a - x, b - y)
                } else {
                    let before = &doc.text[..h.range.start];
                    let left = before
                        .char_indices()
                        .rev()
                        .take(12)
                        .last()
                        .map_or(0, |(i, _)| i);
                    let context = doc.text[left..]
                        .chars()
                        .take(80)
                        .collect::<String>()
                        .replace(['\n', '\r'], " ");
                    format!("{} · {context}", id + 1)
                };
                list = list.child(
                    row()
                        .child(div().flex_1().min_w_0().child(
                            form::check_row(("red-hit", id), title, h.selected).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.doc_mut().hits[id].selected ^= true;
                                    v.refresh_text(cx)
                                }),
                            ),
                        ))
                        .when(h.category == MANUAL, |r| {
                            r.child(secondary(("red-delete", id), "red-delete").on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.doc_mut().hits.remove(id);
                                    cx.notify()
                                }),
                            ))
                        }),
                );
            }
            body = body.child(list);
        }
        body.child(
            section().child(
                form::checkbox("red-reviewed", doc.reviewed).on_click(cx.listener(
                    |v, _, _, cx| {
                        let next = !v.document().unwrap().reviewed;
                        v.doc_mut().reviewed = next;
                        cx.notify()
                    },
                )),
            ),
        )
    }
    fn done(&self, cx: &Context<Self>) -> Div {
        let batch = self.batch.as_ref().unwrap();
        let mut body = form::stack();
        if batch.can_apply() {
            body = body.child(action("flow-retry", false, cx, |v, w, cx| {
                v.run(true, w, cx)
            }))
        }
        if batch
            .files
            .iter()
            .any(|e| e.output.is_none() && e.review.is_none())
        {
            body = body.child(action("red-rescan", false, cx, |v, w, cx| {
                v.run(false, w, cx)
            }))
        }
        for file in &batch.files {
            let status = file.error.unwrap_or(if file.output.is_some() {
                "red-created"
            } else {
                "red-skipped"
            });
            let mut info = card()
                .child(
                    label(ltr(file
                        .source
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()))
                    .truncate(),
                )
                .child(small(tr(status)));
            if let Some(review) = &file.review {
                for (id, key) in CATEGORIES
                    .into_iter()
                    .chain(["red-custom", "red-manual"])
                    .enumerate()
                {
                    let count = review
                        .hits
                        .iter()
                        .filter(|h| h.category == id && h.selected)
                        .count();
                    if count > 0 {
                        info = info.child(small(format!("{} · {count}", tr(key))))
                    }
                }
                info = info
                    .child(small(format!(
                        "{} / {}",
                        review.selected(),
                        review.hits.len()
                    )))
                    .child(hint(tr(if review.picture.is_some() {
                        "red-policy"
                    } else {
                        "red-assets"
                    })))
            }
            body = body.child(info);
        }
        body
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = form::stack();
        let submit = if self.task.is_some() {
            w.request_animation_frame();
            body = body
                .child(form::loading(if self.applying {
                    "red-applying"
                } else {
                    "red-scanning"
                }))
                .child(small(format!(
                    "{} / {}",
                    self.progress.done.load(Relaxed),
                    self.sources.len()
                )));
            action("flow-cancel", false, cx, Self::back)
        } else {
            match self.page {
                Page::Setup => {
                    body = self.setup(cx);
                    form::submit("red-scan", "red-scan", self.ready(), cx, |v, w, cx| {
                        v.run(false, w, cx)
                    })
                }
                Page::Review => {
                    body = self.review(cx);
                    form::submit(
                        "quick-apply",
                        "quick-apply",
                        self.batch.as_ref().is_some_and(Batch::can_apply),
                        cx,
                        |v, w, cx| v.run(true, w, cx),
                    )
                }
                Page::Done => {
                    body = self.done(cx);
                    action("flow-done", true, cx, Self::back)
                }
            }
        };
        let dark = form::dark(w);
        let caption = if self.page == Page::Review && self.task.is_none() {
            format!("{} / {}", self.active + 1, self.sources.len())
        } else {
            crate::shelf::source_count(&self.sources)
        };
        self.pickers
            .scope(form::inline(&self.focus, dark))
            .on_key_down(cx.listener(Self::key))
            .child(form::header(
                small(caption),
                Self::back,
                "red-title",
                Some(submit),
                dark,
                cx,
            ))
            .when_some(self.note, |r, n| r.child(form::validation(tr(n))))
            .child(form::scroll("red-body", &self.scroll).child(body.flex_none()))
    }
}
#[cfg(test)]
pub(super) fn check_inputs(view: &ShelfWindow, cx: &App, count: usize) {
    let panel = view.panel::<Panel>();
    let v = panel.read(cx);
    assert_eq!(v.sources.len(), count);
    assert!(v.page == Page::Setup);
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn redaction_quick_uses_selection_review_delivery_and_snapshot(cx: &mut gpui::TestAppContext) {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let input = dir.join("Review.md");
    let other = dir.join("Other.md");
    fs::write(&input, "one@example.org\npassword: demo\n").unwrap();
    fs::write(&other, "two@example.org").unwrap();
    cx.update(|cx| install(cx, dir.join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[input.clone(), other.clone()]);
            v.shelf.items[0].selected = true;
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.simulate_keystrokes("tab");
    w.run_until_parked();
    assert!(panel.read_with(w, |v, _| v.field == Some(Field::Search)));
    form::click(w, "bulk-clear");
    form::click(w, "red-email");
    w.update(|_, cx| {
        cx.global_mut::<Store>()
            .update(|l| {
                l.privacy.enabled = [false; 7];
                l.privacy.marker = "[MASK]".into()
            })
            .unwrap()
    });
    w.run_until_parked();
    form::click(w, "red-scan");
    panel.read_with(w, |v, _| {
        let batch = v.batch.as_ref().unwrap();
        assert_eq!(batch.files.len(), 1);
        assert_eq!(v.document().unwrap().selected(), 1);
        assert!(!batch.can_apply());
    });
    w.update(|_, cx| {
        cx.global_mut::<Store>()
            .update(|l| l.privacy = Default::default())
            .unwrap()
    });
    w.run_until_parked();
    form::click(w, "red-reviewed");
    form::click(w, "quick-apply");
    w.update(|_, cx| {
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.items.len(), 2);
        let output = shelf.items.iter().find(|i| i.selected).unwrap();
        assert_eq!(
            fs::read_to_string(&output.path).unwrap(),
            "[MASK]\npassword: demo\n"
        );
        assert_eq!(
            fs::read_to_string(input).unwrap(),
            "one@example.org\npassword: demo\n"
        );
        assert!(shelf.items.iter().any(|i| i.path == other));
    });
}
#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn redaction_draw_move_delete_zoom_and_publish_new_shelf(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, point};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("Source.png");
    let bytes = include_bytes!("../../../tests/ocr/en.png");
    std::fs::write(&path, bytes).unwrap();
    cx.update(|cx| {
        install(cx, d.path().join("flows.json"));
        cx.set_global(crate::content::Store::new(d.path()));
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|win, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&path));
            v.perform(crate::ShelfAction::Redact, win, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "bulk-clear");
    panel.update(w, |p, cx| {
        p.show = Show::Manager;
        assert!(!p.ready());
        p.show = Show::New;
        cx.notify();
    });
    form::click(w, "red-scan");
    for zoom in [1, 2, 4] {
        w.run_until_parked();
        let bounds = w.debug_bounds("region-editor").unwrap();
        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
        for (a, b) in [((45., 24.), (90., 40.)), ((60., 30.), (83., 33.))] {
            w.simulate_mouse_down(at(a.0, a.1), MouseButton::Left, Default::default());
            w.simulate_mouse_move(at(b.0, b.1), MouseButton::Left, Default::default());
            w.simulate_mouse_up(at(b.0, b.1), MouseButton::Left, Default::default());
            w.run_until_parked();
        }
        let rect = panel.read_with(w, |p, _| {
            let doc = p.document().unwrap();
            assert_eq!(doc.hits.len(), 1);
            doc.hits[0].boxes[0]
        });
        eprintln!("zoom {zoom}x manual rectangle {rect:?}");
        assert!((rect[0] as i32 * zoom - 160).abs() < 6);
        if zoom != 4 {
            form::click(w, "red-delete");
            assert!(panel.read_with(w, |p, _| p.document().unwrap().hits.is_empty()));
            form::click(w, "red-zoom");
        }
    }
    form::click(w, "video-after");
    form::click(w, "red-reviewed");
    form::click(w, "quick-apply");
    cx.update(|cx| {
        let shelves: Vec<_> = cx
            .windows()
            .into_iter()
            .filter_map(|h| h.downcast::<ShelfWindow>())
            .filter_map(|h| h.read(cx).ok())
            .collect();
        assert_eq!(shelves.len(), 2);
        let target = shelves
            .iter()
            .find(|s| s.history_id != owner.read(cx).history_id)
            .unwrap();
        assert_eq!(target.shelf.selection_count(), 1);
        let output = &target.shelf.items[0].path;
        assert!(output.exists());
        let img = image::open(output).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(45, 19).0, [0, 0, 0, 255]);
        assert_eq!(&std::fs::read(path).unwrap()[..], bytes);
    })
}
