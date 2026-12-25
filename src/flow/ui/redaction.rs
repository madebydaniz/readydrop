use super::*;
use crate::platform::preview;
use crate::ui::components::region::{Position, RegionPreview, Viewport};
use crate::{
    shelf::Source,
    ui::components::{button::secondary, region::Regions, text_preview::TextPreview},
};
use form::{divider, hint, section};
use redact::{Batch, CATEGORIES, CUSTOM, MANUAL, Review, ScanEvent};
use std::collections::HashSet;
mod host;
mod labels;
mod matches;
mod review;
mod selection;
use host::Hosted;
use redact::pattern::Mode as SearchMode;
#[derive(Default)]
struct Location {
    active: Option<usize>,
    part: usize,
    after: bool,
    position: Position,
    frame: Option<RegionPreview>,
    scroll: gpui::UniformListScrollHandle,
    lines: Vec<usize>,
    text: Option<gpui::Entity<TextPreview>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Search,
    AddMatches,
}
impl FieldKey for Field {
    fn left_aligned(self) -> bool {
        self == Self::Search
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Setup,
    Review,
    Done,
}

type Panel = TextForm<Model, Field>;
struct FileView {
    page: usize,
    pages: Vec<Location>,
}
impl Default for FileView {
    fn default() -> Self {
        Self {
            page: 0,
            pages: vec![Location::default()],
        }
    }
}
impl std::ops::Deref for FileView {
    type Target = Location;
    fn deref(&self) -> &Location {
        &self.pages[self.page]
    }
}
impl std::ops::DerefMut for FileView {
    fn deref_mut(&mut self) -> &mut Location {
        &mut self.pages[self.page]
    }
}

struct Model {
    has_pdf: bool,
    has_word: bool,
    has_book: bool,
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
    pending_mark: Option<Uuid>,
    matches: matches::Search,
    #[cfg(test)]
    mark_gate: Option<async_channel::Receiver<()>>,
    page: Page,
    active: usize,
    after: bool,
    note: Option<&'static str>,
    viewport: Viewport,
    image: Option<Regions>,
    detail: Option<gpui::Task<()>>,
    owner: gpui::WindowHandle<ShelfWindow>,
    host: Option<gpui::WindowHandle<Hosted>>,
    _close: Option<gpui::Subscription>,
    locations: Vec<FileView>,
    compact_list: bool,
    search_hidden: bool,
    help_open: bool,
    opening: bool,
    rescan: Option<usize>,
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
    let mut has_pdf = false;
    let sources: Vec<_> = view
        .shelf
        .items
        .iter()
        .filter(|i| (!selected || i.selected) && i.redactable())
        .map(|i| {
            has_pdf |= i.redaction_pdf();
            i.source()
        })
        .collect();
    if sources.is_empty() {
        return;
    }
    let has_book = sources.iter().any(|s| redact::workbook_file(&s.path));
    let has_word = sources.iter().any(|s| redact::word_file(&s.path));
    let shelf = view.media.clone();
    let Some(owner) = w.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    ShelfWindow::inline(w, cx, Panel::size, move |w, cx| {
        let panel = Panel::new(
            Model {
                has_pdf,
                has_word,
                has_book,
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
                pending_mark: None,
                matches: Default::default(),
                #[cfg(test)]
                mark_gate: None,
                page: Page::Setup,
                active: 0,
                after: false,
                note: None,
                viewport: Viewport::default(),
                image: None,
                detail: None,
                owner,
                host: None,
                _close: None,
                locations: vec![],
                compact_list: false,
                search_hidden: false,
                help_open: false,
                opening: false,
                rescan: None,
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
            vec![if self.page == Page::Review {
                Field::AddMatches
            } else {
                Field::Search
            }]
        }
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.matches.help {
            self.matches.help = false;
            cx.notify();
        } else if self.help_open {
            self.help_open = false;
            cx.notify();
        } else {
            self.back(w, cx)
        }
    }
    fn submit(&mut self, _: Field, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Setup {
            self.run(false, w, cx)
        } else {
            self.search(w, cx)
        }
    }
    fn editing_disabled(&self) -> bool {
        (self.task.is_some() && (self.applying || self.page == Page::Setup))
            || self.page == Page::Done
            || (self.page == Page::Review && self.search_hidden)
    }
    fn on_edit(&mut self, _: &mut Context<Self>) {
        self.matches.clear();
        self.matches.show_scan_counts = false;
        self.note = None
    }
}

fn preview_frame(event: ScanEvent<(image::RgbaImage, [u32; 2])>) -> ScanEvent<RegionPreview> {
    match event {
        ScanEvent::Pages(count) => ScanEvent::Pages(count),
        ScanEvent::Preview(n, (image, size)) => {
            ScanEvent::Preview(n, RegionPreview::new(image, size))
        }
        ScanEvent::Complete(n, result) => ScanEvent::Complete(n, result),
    }
}

impl Panel {
    fn size(&self, _: &App) -> gpui::Size<gpui::Pixels> {
        gpui::size(
            px(408.),
            px(558.
                + if self.has_pdf { 78. } else { 0. }
                + if self.has_word { 108. } else { 0. }
                + if self.has_book { 108. } else { 0. }),
        )
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.task.is_some() {
            self.progress.cancel.store(true, Relaxed)
        } else if self.host.is_some() {
            if w.window_handle().downcast::<Hosted>().is_some() {
                self.close_review(w, cx);
            } else {
                self.raise(cx);
            }
        } else if let Some(view) = w.root::<ShelfWindow>().flatten() {
            view.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
        cx.notify()
    }
    fn reset(&mut self) {
        self.matches.clear();
        self.pending_mark = None;
        self.note = None;
        self.field = None;
        self.cancel_drag();
        self.scroll.set_offset(Default::default());
        self.detail = None;
        self.image = None;
        self.compact_list = false;
        self.help_open = false;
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
        if self.mutation_pending() || self.task.is_some() || !self.ready() {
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
        if !apply {
            if self.page == Page::Setup
                && self.matches.mode == SearchMode::Regex
                && !self.query.is_empty()
            {
                self.prepare_pattern(guard, w, cx);
                return;
            }
            self.scan(guard, w, cx);
            return;
        }
        let Some(mut batch) = self.batch.take() else {
            return;
        };
        if !batch.can_apply() {
            self.batch = Some(batch);
            return;
        }
        let prior: HashSet<_> = batch
            .files
            .iter()
            .filter_map(|e| e.output.as_ref().map(|(p, _)| p.clone()))
            .collect();
        self.leave(cx);
        self.reset();
        self.applying = true;
        let progress = Arc::new(Progress::default());
        self.progress = progress.clone();
        let work = cx.background_spawn(async move {
            batch.apply(&progress);
            (batch, guard)
        });
        self.task = Some(cx.spawn_in(w, async move |this, cx| {
            let (batch, _guard) = work.await;
            let _ = this.update_in(cx, |v, _, cx| {
                v.task = None;
                let cancelled = v.progress.cancel.load(Relaxed);
                v.applying = false;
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
                                e.pages[0].as_ref()?.stamp.identity.clone(),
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
                let show = v.show;
                let _ = v
                    .owner
                    .update(cx, |view, w, cx| results.publish(show, view, w, cx));
                let pending = batch
                    .files
                    .iter()
                    .any(|e| e.output.is_none() && (e.error.is_some() || e.pending()));
                v.page = if !cancelled && !pending {
                    Page::Done
                } else {
                    Page::Review
                };
                let active = batch
                    .files
                    .iter()
                    .position(|f| f.output.is_none() && (f.error.is_some() || !f.reviewed()))
                    .unwrap_or(v.active);
                for (view, e) in v.locations.iter_mut().zip(&batch.files) {
                    if e.error == Some(CHANGED) {
                        *view = FileView::default()
                    }
                }
                v.batch = Some(batch);
                if v.page == Page::Review {
                    v.load(active, cx);
                }
                if cancelled {
                    v.note = Some("flow-stopped")
                }
                cx.notify()
            });
        }));
        cx.notify()
    }
    fn scan(&mut self, guard: Arc<crate::updates::Work>, w: &mut Window, cx: &mut Context<Self>) {
        let only = self.rescan.take();
        let Some(batch) = self.batch.as_mut() else {
            return;
        };
        if batch.files.is_empty() {
            return;
        }
        if let Some(i) = only {
            batch.files[i].error = None;
        }
        let needs_ocr = batch
            .files
            .iter()
            .any(|f| f.pending() && !redact::text_source(&f.source.path));
        let models =
            if needs_ocr && (batch.preferences.enabled.contains(&true) || !batch.query.empty()) {
                cx.try_global::<ocr::models::Manager>()
                    .map(|m| m.acquire([batch.settings.languages]))
                    .transpose()
            } else {
                Ok(None)
            };
        let count = batch.files.len();
        let scan = batch.scanner(only);
        let progress = Arc::new(Progress::default());
        self.progress = progress.clone();
        self.note = None;
        self.locations.resize_with(count, FileView::default);
        // Scanned data moves into the editor once. The scan budget covers queued frames too.
        let (send, receive) = async_channel::unbounded();
        let work = cx.background_spawn(async move {
            let models = models
                .as_ref()
                .map(|lease| lease.as_ref().map(|l| l.directory()))
                .map_err(|s| *s);
            scan.run(&progress, models, |i, result| {
                let item = preview_frame(result);
                if send.try_send((i, item)).is_err() {
                    progress.cancel.store(true, Relaxed);
                }
            });
            guard
        });
        self.task = Some(cx.spawn_in(w, async move |this, cx| {
            while let Ok((i, item)) = receive.recv().await {
                if this
                    .update_in(cx, |v, _, cx| v.scanned(i, item, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _guard = work.await;
            let _ = this.update_in(cx, |v, _, cx| {
                v.task = None;
                if v.progress.cancel.load(Relaxed) {
                    let model = &mut v.model;
                    if let Some(batch) = &model.batch {
                        for (place, e) in model.locations.iter_mut().zip(&batch.files) {
                            for (location, page) in place.pages.iter_mut().zip(&e.pages) {
                                if page.is_none() {
                                    location.frame = None
                                }
                            }
                        }
                    }
                    v.note = Some("flow-stopped");
                }
                if option_env!("RD_UPDATER_TEST_PROFILE").is_some()
                    && std::env::args_os().any(|a| a == "--qa-redaction")
                {
                    eprintln!(
                        "Redaction scan {} suggestions",
                        v.document().map_or(0, |d| d.hits.len())
                    );
                }
                cx.notify()
            });
        }));
        if self.page == Page::Setup {
            self.begin_review(0, w, cx);
        }
        cx.notify()
    }

    fn scanned(&mut self, i: usize, item: ScanEvent<RegionPreview>, cx: &mut Context<Self>) {
        let m = &mut self.model;
        let Some(batch) = m.batch.as_mut() else {
            return;
        };
        let file = &mut batch.files[i];
        let view = &mut m.locations[i];
        match item {
            ScanEvent::Pages(count) => {
                m.has_pdf = true;
                file.set_count(count);
                view.pages.resize_with(count, Location::default);
                view.page = view.page.min(count - 1);
            }
            ScanEvent::Preview(n, frame) => {
                view.pages[n].frame = Some(frame);
                if m.active != i || view.page != n {
                    return;
                }
            }
            ScanEvent::Complete(n, result) => {
                let failed = result.is_err();
                file.scanned(n, result);
                if failed {
                    *view = FileView::default();
                }
                if m.active == i && (failed || view.page == n) {
                    self.load(i, cx)
                }
            }
        }
        cx.notify()
    }

    fn begin_review(&mut self, i: usize, w: &Window, cx: &mut Context<Self>) {
        self.page = Page::Review;
        self.matches.show_scan_counts = self.matches.mode == SearchMode::Regex;
        if self.matches.mode == SearchMode::Plain {
            self.query = Editor::default();
        }
        self.load(i, cx);
        self.open_review(w, cx);
    }

    fn document(&self) -> Option<&Review> {
        self.batch.as_ref()?.files[self.active].pages[self.locations[self.active].page].as_ref()
    }
    fn setup(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = &cx.global::<Store>().library.privacy;
        let places = self
            .pickers
            .field("quick-show", self.show, &quick::PLACES, cx, |v, t| {
                v.show = t
            });
        form::stack()
            .child(hint(tr("red-review-note")))
            .when(self.has_pdf, |s| s.child(hint(tr("red-pdf-policy"))))
            .when(self.has_book, |s| s.child(hint(tr("red-sheet-policy"))))
            .when(self.has_word, |s| s.child(hint(tr("red-word-policy"))))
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
            .child(hint(tr("red-manual-note")))
    }
    fn done(&self, _cx: &Context<Self>) -> Div {
        let batch = self.batch.as_ref().unwrap();
        let mut body = form::stack();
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
            if let Some(review) = &file.pages[0] {
                for (id, key) in CATEGORIES
                    .into_iter()
                    .chain(["red-custom", "red-manual", "red-regex"])
                    .enumerate()
                {
                    let count = file
                        .pages
                        .iter()
                        .flatten()
                        .flat_map(|d| &d.hits)
                        .filter(|h| h.category == id && h.selected)
                        .count();
                    if count > 0 {
                        info = info.child(small(format!("{} · {count}", tr(key))))
                    }
                }
                info = info
                    .child(small(format!(
                        "{} · {} / {}",
                        tr("red-file-selected"),
                        file.selected(),
                        file.pages
                            .iter()
                            .flatten()
                            .map(|d| d.hits.len())
                            .sum::<usize>()
                    )))
                    .child(hint(tr(if file.pdf {
                        "red-pdf-policy"
                    } else if review.book.is_some() {
                        "red-sheet-policy"
                    } else if review.word.is_some() {
                        "red-word-policy"
                    } else if review.picture.is_some() {
                        "red-policy"
                    } else if redact::plain_file(&file.source.path) {
                        "red-text-policy"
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
        let dark = form::dark(w);
        let hosted = w.window_handle().downcast::<Hosted>().is_some();
        let base = form::inline(&self.focus, dark).on_key_down(cx.listener(
            move |v, e: &gpui::KeyDownEvent, w, cx| {
                if hosted
                    && v.page == Page::Review
                    && !v.after
                    && v.field.is_none()
                    && !v.applying
                    && v.image.is_some()
                    && matches!(e.keystroke.key.as_str(), "delete" | "backspace")
                    && let Some(id) = v.locations[v.active].active
                {
                    v.remove_box(id, cx);
                    cx.stop_propagation();
                    return;
                }
                v.key(e, w, cx)
            },
        ));
        if !hosted && (self.host.is_some() || self.page != Page::Setup) {
            return base
                .justify_center()
                .items_center()
                .child(small(tr("red-title")))
                .when(self.host.is_none(), |el| {
                    el.when_some(self.note, |el, n| el.child(form::validation(tr(n))))
                })
                .child(action("red-open", true, cx, |v, w, cx| {
                    if v.host.is_some() {
                        v.raise(cx)
                    } else {
                        v.open_review(w, cx)
                    }
                }))
                .into_any_element();
        }
        if self.applying {
            w.request_animation_frame();
            return base
                .justify_center()
                .items_center()
                .child(form::loading("red-applying"))
                .child(small(format!(
                    "{} {} / {}",
                    tr("red-file"),
                    self.progress.file.load(Relaxed),
                    self.sources.len()
                )))
                .when(
                    self.sources
                        .get(self.progress.file.load(Relaxed).wrapping_sub(1))
                        .is_some_and(|s| !redact::text_source(&s.path))
                        && self.has_pdf
                        && self.progress.pages.load(Relaxed) > 0,
                    |r| {
                        r.child(small(format!(
                            "{} {} / {}",
                            tr("red-page"),
                            self.progress.page.load(Relaxed),
                            self.progress.pages.load(Relaxed)
                        )))
                    },
                )
                .child(action("flow-cancel", false, cx, Self::back))
                .into_any_element();
        }
        if self.page == Page::Review {
            self.search_hidden = !self.search_visible(w);
            if self.search_hidden {
                self.field = None;
            }
            return self.review(w, cx, base).into_any_element();
        }
        let (submit, body) = if self.page == Page::Setup {
            (
                form::submit(
                    "red-scan",
                    "red-scan",
                    self.ready() && !self.mutation_pending(),
                    cx,
                    |v, w, cx| v.run(false, w, cx),
                ),
                self.setup(dark, cx),
            )
        } else {
            (action("red-close", true, cx, Self::back), self.done(cx))
        };
        self.pickers
            .scope(base)
            .child(form::header(
                small(crate::shelf::source_count(&self.sources)),
                Self::back,
                "red-title",
                Some(submit),
                dark,
                cx,
            ))
            .when_some(self.note, |r, n| r.child(form::validation(tr(n))))
            .child(form::scroll("red-body", &self.scroll).child(body.flex_none()))
            .into_any_element()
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
mod tests;
