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
mod present;
mod quick;
mod render;
use quick::Show;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Tools,
    Quick(Tool),
    Flow,
}

impl gpui::Global for Store {}
pub(crate) fn install(cx: &mut App, path: PathBuf) {
    cx.set_global(Store::open(path));
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Name,
    Pixels,
    Quality,
    Margin,
    Title,
}
impl FieldKey for Field {
    fn numeric(self) -> bool {
        matches!(self, Self::Pixels | Self::Quality)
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
    screen: Screen,
    mode: Mode,
    show: Show,
    copy: bool,
    plan: Plan,
    fields: [Editor; 5],
    active: usize,
    shelf: Defaults,
    dir: PathBuf,
    more: bool,
    keep: bool,
    replace: bool,
    compact: bool,
    progress: Arc<Progress>,
    task: Option<gpui::Task<()>>,
    picker: Option<gpui::Task<()>>,
    report: Report,
    note: Option<&'static str>,
    selected: bool,
}
impl Drop for Model {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Relaxed);
    }
}
pub(crate) fn open(
    view: &ShelfWindow,
    tool: Option<Tool>,
    window: &Window,
    cx: &mut Context<ShelfWindow>,
) {
    let selected = view.shelf.selection_count() > 0;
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
                screen: Screen::Scan,
                mode: tool.map_or(Mode::Tools, Mode::Quick),
                show: Show::Current,
                copy: true,
                plan: Plan::default(),
                fields: Default::default(),
                active: 0,
                shelf,
                dir,
                more: false,
                keep: false,
                replace: false,
                compact: false,
                progress,
                task: Some(task),
                picker: None,
                report: Report::default(),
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
    fn defaults(&self, cx: &App) -> Defaults {
        cx.try_global::<Store>()
            .map(|s| s.library.defaults.effective(&self.shelf))
            .unwrap_or_else(|| self.shelf.clone())
    }
    fn quick_resize(&self) -> bool {
        self.mode == Mode::Quick(Resize)
    }
    fn job(&self) -> Job {
        Job {
            plan: self.plan.clone(),
            destination: if self.quick_resize() {
                job::Destination::QuickResize { copy: self.copy }
            } else {
                job::Destination::Flow {
                    dir: self.dir.clone(),
                    keep: self.keep,
                    replace: self.replace,
                }
            },
        }
    }
    fn step_error(&self, index: usize, preview: &Result<Vec<Item>>) -> Option<&'static str> {
        let step = &self.plan.steps[index];
        preview.as_ref().err().copied().or_else(|| {
            (step.tool == Merge && step.inputs.len() < 2).then_some("flow-merge-minimum")
        })
    }

    fn valid(&self) -> bool {
        !self.plan.steps.is_empty()
            && self
                .plan
                .preview()
                .iter()
                .enumerate()
                .all(|(i, output)| self.step_error(i, output).is_none())
    }
}
fn number(s: &str) -> String {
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
        let [name, limit, quality, margin, _] = &m.fields;
        s.name = name.to_string();
        s.options.limit = number(limit).parse().unwrap_or_default();
        s.options.quality = number(quality).parse().unwrap_or_default();
        s.options.margin = number(margin).parse().unwrap_or(u32::MAX);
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
        if self.quick_resize() && self.screen != Screen::Tools {
            let height = match self.screen {
                Screen::Scan | Screen::Edit => self.quick_height(),
                Screen::Run => 180.,
                Screen::Pick => (110. + self.plan.files.len() as f32 * 52.).clamp(210., 430.),
                _ => 320.,
            };
            return gpui::size(px(if self.compact { 408. } else { 440. }), px(height));
        }
        gpui::size(
            px(if self.compact { 408. } else { 546. }),
            px(if self.compact { 526. } else { 586. }),
        )
    }
    fn go(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.field = None;
        self.cancel_drag();
        self.scroll.set_offset(Default::default());
        self.note = None;
        self.screen = screen;
        cx.notify();
    }
    fn edit(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active = index;
        if self.mode != Mode::Flow {
            self.mode = Mode::Quick(self.step().tool);
        }
        let s = self.step();
        let o = s.options;
        let name = s.name.clone();
        for (i, t) in [
            name,
            o.limit.to_string(),
            o.quality.to_string(),
            o.margin.to_string(),
        ]
        .into_iter()
        .enumerate()
        {
            self.fields[i] = t.into()
        }
        self.go(Screen::Edit, cx)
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
            Screen::Pick if self.quick_resize() => self.go(Screen::Edit, cx),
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
        let job = self.job();
        let prior = if retry {
            self.report.files.clone()
        } else {
            vec![]
        };
        self.progress = Arc::new(Progress::default());
        let p = self.progress.clone();
        self.go(Screen::Run, cx);
        let previous = prior.len();
        let work = cx.background_spawn(async move { job.run(&p, &prior) });
        self.task = Some(cx.spawn_in(w, async move |this, cx| {
            let report = work.await;
            let _ = this.update_in(cx, |s, w, cx| {
                if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    if s.quick_resize() {
                        let success = !report.cancelled && report.errors.is_empty();
                        view.update(cx, |v, cx| {
                            s.present(&report.files[previous.min(report.files.len())..], v, w, cx);
                            if success {
                                v.restore_shelf(w, cx);
                            }
                        });
                        if success {
                            return;
                        }
                    } else if !report.files.is_empty() {
                        view.update(cx, |v, cx| s.publish(v, &report, w, cx))
                    }
                }
                s.report = report;
                s.go(Screen::Done, cx);
            });
        }));
    }
    fn publish(
        &self,
        v: &mut ShelfWindow,
        r: &Report,
        w: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        let paths: Vec<_> = r.files.iter().map(|f| f.path.clone()).collect();
        v.collect(&paths, w, cx);
        for f in &r.files {
            if let Some(key) = f.replace
                && v.shelf.items.iter().any(|i| i.path == f.path)
                && let Some(src) = self.plan.files.iter().find(|i| i.key == key)
                && let Ok((stamp, _)) = &src.info
            {
                v.shelf.items.retain(|i| {
                    i.path != src.path || i.reference.identity().as_ref() != Some(&stamp.identity)
                })
            }
        }
        for item in &mut v.shelf.items {
            item.selected = paths.contains(&item.path)
        }
        v.refresh_title(w, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
