use super::*;
use crate::{
    ShelfWindow,
    i18n::tr,
    ui::components::{
        form::{self, ButtonStyle, action, card, label, ltr, row, small, toggle},
        input::{Editor, FieldKey, Fields, TextForm},
    },
};
use gpui::{App, Context, Div, Render, Window, div, prelude::*, px, rgb, rgba};
use job::{Job, Progress, Report};
use recipes::Store;
use std::sync::{Arc, atomic::Ordering::Relaxed};
mod controls;
pub(super) use controls::input_controls;
pub(crate) mod preferences;
pub(super) mod present;
pub(super) mod quick;
pub(crate) mod redaction;
mod render;
pub(crate) mod setup;
use quick::Show;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Quick(Tool),
    Flow,
}

impl gpui::Global for Store {}
pub(crate) fn install(cx: &mut App, path: PathBuf) {
    let store = Store::open(path);
    redact::recover(&store.results());
    cx.set_global(store);
}

pub(crate) fn install_models(cx: &mut App, dir: &Path, fresh: bool, locale: &str) {
    if fresh {
        let store = cx.global_mut::<Store>();
        if store.library.languages.is_none()
            && !store.library.defaults.custom(Extract)
            && !store.library.defaults.custom(Searchable)
        {
            let first = ocr::models::Languages::preferred(locale);
            if store.update(|l| l.languages = Some(first)).is_err() {
                store.unreadable = true;
            }
        }
    }
    cx.set_global(ocr::models::Manager::open(dir));
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Name,
    Pixels,
    Margin,
    Title,
}
impl FieldKey for Field {
    fn numeric(self) -> bool {
        matches!(self, Self::Pixels)
    }
    fn left_aligned(self) -> bool {
        true
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Scan,
    Tools,
    Change,
    Edit,
    Pick,
    Save,
    Defaults,
    Run,
    Done,
}
type Panel = TextForm<Model, Field>;
struct Model {
    inherited: std::collections::HashSet<uuid::Uuid>,
    document_edits: std::collections::HashMap<Uuid, quick::DocumentEdits>,
    _defaults: gpui::Subscription,
    screen: Screen,
    content_height: Option<f32>,
    loading_height: f32,
    mode: Mode,
    show: Show,
    copy: bool,
    plan: Plan,
    fields: [Editor; 4],
    active: usize,
    shelf: Defaults,
    dir: PathBuf,
    results: PathBuf,
    result_id: Uuid,
    folder: Option<PathBuf>,
    more: bool,
    keep: bool,
    replace: bool,
    progress: Arc<Progress>,
    task: Option<gpui::Task<()>>,
    picker: Option<gpui::Task<()>>,
    report: Report,
    markdown_file: Option<usize>,
    preview: Option<gpui::Entity<crate::ui::components::text_preview::TextPreview>>,
    note: Option<&'static str>,
    selected: bool,
}
impl Drop for Model {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Relaxed);
    }
}
fn effective_defaults(shelf: &Defaults, cx: &App) -> Defaults {
    let store = cx.try_global::<Store>();
    let mut defaults = store.map_or_else(|| shelf.clone(), |s| s.library.defaults.effective(shelf));
    if !defaults.custom(Extract)
        && let Some(languages) = store
            .and_then(|s| s.library.languages)
            .filter(|l| !l.empty())
    {
        let mut options = Options::default();
        options.ocr.languages = languages;
        defaults.set(Extract, Some(options));
    }
    if !shelf.custom(Searchable) && (shelf.custom(Extract) || !defaults.custom(Searchable)) {
        let mut options = defaults.get(Searchable);
        options.ocr.languages = defaults.get(Extract).ocr.languages;
        defaults.set(Searchable, Some(options));
    }
    let mut word = defaults.get(Word);
    word.ocr.languages = defaults.get(Extract).ocr.languages;
    defaults.set(Word, Some(word));
    let mut documents = defaults.get(Markdown);
    documents.ocr.languages = defaults.get(Extract).ocr.languages;
    defaults.set(Markdown, Some(documents));
    defaults
}
pub(crate) fn open(
    view: &ShelfWindow,
    tool: Option<Tool>,
    window: &Window,
    cx: &mut Context<ShelfWindow>,
) {
    let selected = view.shelf.has_selection();
    let sources: Vec<_> = view
        .shelf
        .items
        .iter()
        .filter(|i| !selected || i.selected)
        .map(|i| i.source())
        .collect();
    if sources.is_empty() {
        return;
    }
    let shelf = view.media.clone();
    ShelfWindow::inline(window, cx, Panel::size, move |w, cx| {
        let dir = dirs::desktop_dir()
            .filter(|p| p.is_dir())
            .or_else(|| sources[0].path.parent().map(Path::to_owned))
            .unwrap_or_default();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let loading_height = tool.map_or(526., |t| {
            Panel::loading_height(t, &sources, effective_defaults(&shelf, cx).get(t), cx)
        });
        if option_env!("RD_UPDATER_TEST_PROFILE").is_some() && tool == Some(Markdown) {
            eprintln!("Markdown scan height {loading_height}");
        }
        let work = cx.background_spawn(async move { job::scan(sources, &p) });
        let task = cx.spawn(async move |this, cx| {
            let files = work.await;
            let _ = this.update(cx, |v: &mut Panel, cx| {
                v.plan.files = files;
                if let Some(tool) = tool {
                    v.add(tool, cx)
                } else {
                    v.go(Screen::Tools, cx)
                }
            });
        });
        let panel = Panel::new(
            Model {
                inherited: Default::default(),
                document_edits: Default::default(),
                _defaults: cx
                    .observe_global::<Store>(|this: &mut Panel, cx| this.refresh_defaults(cx)),
                screen: Screen::Scan,
                content_height: None,
                loading_height,
                mode: tool.map_or(Mode::Flow, Mode::Quick),
                show: Show::Current,
                copy: true,
                plan: Plan::default(),
                fields: Default::default(),
                active: 0,
                shelf,
                dir,
                results: cx
                    .try_global::<Store>()
                    .map(Store::results)
                    .unwrap_or_default(),
                folder: cx
                    .try_global::<Store>()
                    .and_then(|store| store.library.last_pdf_dir.clone())
                    .filter(|p| tool.is_some_and(Tool::document) && p.is_absolute() && p.is_dir()),
                more: false,
                keep: false,
                replace: false,
                progress,
                task: Some(task),
                picker: None,
                report: Report::default(),
                result_id: Uuid::new_v4(),
                preview: None,
                markdown_file: None,
                note: None,
                selected,
            },
            cx,
        );
        w.focus(&panel.focus, cx);
        panel
    });
}
impl Model {
    fn step(&self) -> &Step {
        &self.plan.steps[self.active]
    }
    fn step_mut(&mut self) -> &mut Step {
        &mut self.plan.steps[self.active]
    }
    fn options_mut(&mut self) -> &mut Options {
        let id = self.step().id;
        self.inherited.remove(&id);
        &mut self.step_mut().options
    }
    fn model_problem(&self, cx: &App) -> Option<&'static str> {
        let m = cx.try_global::<ocr::models::Manager>()?;
        for s in self.plan.steps.iter().filter(|s| self.plan.needs_models(s)) {
            if m.readiness(cx) == Some(false) {
                return Some(ocr::RUNTIME);
            }
            if m.installed().next().is_none() {
                return Some("model-none");
            }
            if s.options
                .ocr
                .languages
                .ids()
                .any(|id| m.display_status(id) != ocr::models::Status::Installed)
            {
                return Some("ocr-language-missing");
            }
        }
        None
    }
    fn defaults(&self, cx: &App) -> Defaults {
        effective_defaults(&self.shelf, cx)
    }
    fn is_quick(&self) -> bool {
        matches!(self.mode, Mode::Quick(_))
    }
    fn quick_output(&self) -> QuickOutput {
        self.plan.quick_output(self.step())
    }
    fn uses_results(&self) -> bool {
        self.quick_output() == QuickOutput::Results
    }
    fn in_place(&self) -> bool {
        self.is_quick() && !self.copy && self.quick_output() == QuickOutput::CopyOrUpdate
    }
    fn save_row(&self) -> bool {
        self.is_quick() && self.show.save_row(self.in_place())
    }
    fn needs_folder(&self) -> bool {
        self.save_row() && self.uses_results() && !self.folder.as_ref().is_some_and(|p| p.is_dir())
    }
    fn offer_alternate(&self) -> bool {
        self.is_quick()
            && !self.in_place()
            && self
                .report
                .errors
                .iter()
                .any(|e| matches!(e.2, "quick-write" | "flow-write"))
    }
    fn delivery(&self) -> job::Delivery {
        self.show.delivery(
            self.folder.as_deref(),
            self.in_place(),
            self.uses_results().then_some(self.results.as_path()),
            self.offer_alternate(),
        )
    }
    fn job(&self) -> Job {
        Job {
            plan: self.plan.clone(),
            destination: if self.is_quick() {
                job::Destination::Quick(self.delivery())
            } else {
                job::Destination::Flow {
                    dir: self.dir.clone(),
                    keep: self.keep,
                    replace: self.replace,
                }
            },
        }
    }
    fn valid(&self) -> bool {
        !self.plan.steps.is_empty()
            && !self.needs_folder()
            && self.plan.preview().iter().all(Result::is_ok)
    }
}
pub(super) fn number(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            _ => c,
        })
        .collect()
}
impl Fields<Field> for Panel {
    fn editor(&self, k: Field) -> &Editor {
        &self.fields[k as usize]
    }
    fn editor_mut(&mut self, k: Field) -> &mut Editor {
        &mut self.fields[k as usize]
    }
    fn on_edit(&mut self, _: &mut Context<Self>) {
        self.note = None;
        let m = &mut self.model;
        if m.screen != Screen::Edit {
            return;
        }
        let s = &mut m.plan.steps[m.active];
        let [name, limit, margin, _] = &m.fields;
        s.name = name.to_string();
        let before = s.options;
        s.options.limit = number(limit).parse().unwrap_or_default();
        s.options.margin = number(margin).parse().unwrap_or(u32::MAX);
        if s.options != before {
            m.inherited.remove(&s.id);
        }
    }
    fn focus_order(&self, _: &App) -> Vec<Field> {
        match self.screen {
            Screen::Save => vec![Field::Title],
            Screen::Edit => self.visible_fields(),
            _ => vec![],
        }
    }
    fn editing_disabled(&self) -> bool {
        !matches!(self.screen, Screen::Save | Screen::Edit)
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.back(w, cx)
    }
    fn submit(&mut self, k: Field, _: &mut Window, cx: &mut Context<Self>) {
        self.field = None;
        if k == Field::Title {
            self.save(cx)
        }
        cx.notify()
    }
}
impl Panel {
    fn size(&self, _: &App) -> gpui::Size<gpui::Pixels> {
        if self.is_quick() && self.screen != Screen::Tools {
            let height = self.content_height.unwrap_or(match self.screen {
                Screen::Scan | Screen::Edit => self.loading_height,
                Screen::Run => 180.,
                Screen::Pick => (110. + self.plan.files.len() as f32 * 52.).clamp(210., 430.),
                _ => 320.,
            });
            return gpui::size(px(408.), px(height));
        }
        gpui::size(px(408.), px(526.))
    }
    fn go(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.field = None;
        self.cancel_drag();
        self.scroll.set_offset(Default::default());
        self.note = None;
        self.content_height = None;
        self.screen = screen;
        cx.notify();
    }
    fn edit(&mut self, index: usize, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Done | Screen::Run) {
            self.sync_inherited(cx);
        }
        self.active = index;
        if self.mode != Mode::Flow {
            self.mode = Mode::Quick(self.step().tool);
        }
        let s = self.step();
        let o = s.options;
        let name = s.name.clone();
        for (i, t) in [name, o.limit.to_string(), o.margin.to_string()]
            .into_iter()
            .enumerate()
        {
            self.fields[i] = t.into()
        }
        self.go(Screen::Edit, cx)
    }
    fn load_recipe(&mut self, recipe: &recipes::Recipe) {
        self.inherited.clear();
        self.document_edits.clear();
        self.plan.load(recipe);
    }
    fn refresh_defaults(&mut self, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Run | Screen::Done) {
            return;
        }
        self.sync_inherited(cx);
        cx.notify();
    }
    fn sync_inherited(&mut self, cx: &App) {
        let defaults = self.defaults(cx);
        let m = &mut self.model;
        for (i, s) in m.plan.steps.iter_mut().enumerate() {
            if !m.inherited.contains(&s.id) {
                continue;
            }
            let mut o = defaults.get(s.tool);
            if s.tool == Markdown
                && let Some(edits) = m.document_edits.get(&s.id)
            {
                if edits.mode {
                    o.markdown.mode = s.options.markdown.mode
                }
                if edits.sheets {
                    o.markdown.all = s.options.markdown.all
                }
                if edits.language {
                    o.ocr.languages = s.options.ocr.languages
                }
            }
            if s.options != o {
                s.options = o;
                if m.active == i {
                    m.fields[1] = o.limit.to_string().into();
                    m.fields[2] = o.margin.to_string().into();
                }
            }
        }
    }
    fn add(&mut self, t: Tool, cx: &mut Context<Self>) {
        if self.plan.steps.len() >= MAX_STEPS {
            return;
        }
        let o = self.defaults(cx).get(t);
        let promote = matches!(self.mode, Mode::Quick(_)) && !self.plan.steps.is_empty();
        if promote {
            self.mode = Mode::Flow
        }
        self.plan.add(t, o);
        let id = self.plan.steps.last().unwrap().id;
        self.inherited.insert(id);
        self.more = false;
        self.edit(self.plan.steps.len() - 1, cx);
        if promote {
            self.note = Some("quick-flow-note")
        }
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.screen {
            Screen::Run => {
                self.progress.cancel.store(true, Relaxed);
                cx.notify()
            }
            Screen::Tools if !self.plan.steps.is_empty() => self.edit(self.active, cx),
            Screen::Pick if self.is_quick() => self.go(Screen::Edit, cx),
            Screen::Change | Screen::Pick | Screen::Defaults | Screen::Save => {
                self.edit(self.active, cx)
            }
            _ => {
                if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    view.update(cx, |v, cx| v.restore_shelf(w, cx))
                }
            }
        }
    }
    fn choose(&mut self, w: &Window, cx: &mut Context<Self>) {
        let response = crate::transfer::choose_folder(w, cx, "arc-destination");
        self.picker = Some(cx.spawn(async move |this, cx| {
            let result = response.await;
            let _ = this.update(cx, |s, cx| {
                s.picker = None;
                match result {
                    Ok(Some(dir)) if s.is_quick() => {
                        s.folder = Some(dir);
                        s.note = None;
                    }
                    Ok(Some(dir)) => s.dir = dir,
                    Err(_) => s.note = Some("flow-write"),
                    _ => (),
                }
                cx.notify()
            });
        }));
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.fields[Field::Title as usize].trim().to_owned();
        if name.is_empty() || name.len() > 100 || !self.valid() {
            self.note = Some("flow-invalid-name");
            cx.notify();
            return;
        }
        let recipe = self.plan.recipe();
        if cx
            .global_mut::<Store>()
            .update(|l| {
                l.recipes.insert(name, recipe);
            })
            .is_err()
        {
            self.note = Some("flow-store-error")
        } else {
            self.edit(self.active, cx);
            self.note = Some("flow-saved")
        }
        cx.notify()
    }
    fn start(&mut self, retry: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.valid() || self.picker.is_some() || self.screen == Screen::Run {
            return;
        }
        let Some(work_guard) = crate::updates::work(cx) else {
            return;
        };
        let job = self.job();
        let languages = job
            .plan
            .steps
            .iter()
            .filter(|s| job.plan.needs_models(s))
            .map(|s| s.options.ocr.languages);
        let models = match cx
            .try_global::<ocr::models::Manager>()
            .map(|m| m.acquire(languages))
            .transpose()
        {
            Ok(models) => models,
            Err(reason) => {
                self.note = Some(reason);
                cx.notify();
                return;
            }
        };
        let prior = if retry {
            self.report.files.clone()
        } else {
            self.result_id = Uuid::new_v4();
            vec![]
        };
        self.progress = Arc::new(Progress::default());
        let p = self.progress.clone();
        self.go(Screen::Run, cx);
        let remember = match &job.destination {
            job::Destination::Quick(job::Delivery::Folder(dir)) if self.step().tool.document() => {
                Some(dir.clone())
            }
            _ => None,
        };
        let cache = if retry {
            std::mem::take(&mut self.report.text.cache)
        } else {
            ocr::Cache::default()
        };
        self.preview = None;
        self.markdown_file = None;
        let cancel = p.clone();
        let work = spawn_job(
            cx,
            move || cancel.cancel.store(true, Relaxed),
            move || (job.execute(&p, &prior, cache, models), work_guard),
        );
        self.task = Some(cx.spawn_in(w, async move |this, cx| {
            let (mut report, _work) = work.await;
            let _ = this.update_in(cx, |s, w, cx| {
                if !report.cancelled {
                    s.preview = report.text.preview.take().map(|text| {
                        crate::ui::components::text_preview::TextPreview::new(text, cx)
                    });
                }
                if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    if s.is_quick() {
                        let success = !report.cancelled && report.errors.is_empty();
                        let save_failed = success
                            && remember.is_some_and(|dir| {
                                cx.try_global::<Store>().is_some()
                                    && cx
                                        .global_mut::<Store>()
                                        .update(|l| l.last_pdf_dir = Some(dir))
                                        .is_err()
                            });
                        let close = success
                            && !save_failed
                            && !matches!(
                                s.step().tool,
                                Extract | Word | Markdown | Compress | Optimize
                            )
                            && !(s.step().tool == Searchable && s.scan_errors().next().is_some());
                        view.update(cx, |v, cx| {
                            s.present(&report.files, retry, v, w, cx);
                            if close {
                                crate::ui::components::prompt::summary(
                                    cx,
                                    s.step().tool.label(),
                                    s.result_text(&report),
                                );
                                v.restore_shelf(w, cx);
                            }
                        });
                        if close {
                            return;
                        }
                        if save_failed {
                            s.report = report;
                            if let Some(i) =
                                s.report.files.iter().position(|f| f.markdown.is_some())
                            {
                                s.show_markdown(i, cx);
                            }
                            s.go(Screen::Done, cx);
                            s.note = Some("flow-store-error");
                            return;
                        }
                    } else if !report.files.is_empty() {
                        view.update(cx, |v, cx| s.publish(v, &report, w, cx))
                    }
                }
                if s.is_quick() && s.show != Show::Manager && !retry {
                    s.folder = None;
                }
                s.report = report;
                if let Some(i) = s.report.files.iter().position(|f| f.markdown.is_some()) {
                    s.show_markdown(i, cx);
                }
                s.go(Screen::Done, cx);
            });
        }));
    }
    fn show_markdown(&mut self, i: usize, cx: &mut Context<Self>) {
        let file = self.report.files[i].clone();
        self.markdown_file = Some(i);
        self.preview = None;
        let work = cx.background_spawn(async move { file.preview_markdown() });
        self.picker = Some(cx.spawn(async move |this, cx| {
            let text = work.await;
            let _ = this.update(cx, |v, cx| {
                v.picker = None;
                match text {
                    Ok(s) => {
                        v.preview =
                            Some(crate::ui::components::text_preview::TextPreview::new(s, cx))
                    }
                    Err(k) => v.note = Some(k),
                }
                cx.notify()
            });
        }));
        cx.notify();
    }
    fn result_text(&self, report: &Report) -> String {
        if self.step().tool == Extract && !report.cancelled {
            if let [(_, _, reason @ ("ocr-blank" | "ocr-empty"))] = report.errors.as_slice() {
                return tr(reason);
            }
            return tr(
                if !report.errors.is_empty() || self.scan_errors().next().is_some() {
                    "ocr-partial"
                } else {
                    "ocr-ready"
                },
            );
        }
        let same = report.files.iter().filter(|f| f.unchanged).count();
        let unchanged = if matches!(self.step().tool, Optimize | Compress) {
            "flow-no-win"
        } else {
            "quick-unchanged"
        };
        format!(
            "{} {} · {} {} · {} {}",
            tr(if matches!(self.step().tool, Compress | Optimize) {
                "compress-reduced"
            } else {
                "quick-ok"
            }),
            report.files.len() - same,
            tr(unchanged),
            same,
            tr("flow-errors"),
            report.errors.len()
                + if matches!(self.step().tool, Searchable | Word | Markdown | Optimize) {
                    self.scan_errors().count()
                } else {
                    0
                }
        )
    }
    fn publish(
        &self,
        v: &mut ShelfWindow,
        r: &Report,
        w: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        self.present(&r.files, false, v, w, cx);
    }
}

#[cfg(test)]
mod tests;
