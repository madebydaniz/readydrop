use super::super::{
    recipes::Store,
    ui::{
        present::{Publication, Results},
        quick::{self, Show},
    },
};
use super::adapter::Clip;
use super::*;
use crate::{
    ShelfWindow,
    i18n::tr,
    shelf::Source,
    ui::components::{
        button::secondary,
        form::{
            self, action, card, divider, field_row, hint, label, row, section, small, toggle_row,
        },
        frame,
        input::{Editor, FieldKey, Fields, TextForm},
        slider::percent_slider,
    },
};
use batch::{Frame, Report};
use gpui::{App, Context, Div, Window, div, prelude::*, px};
use overlay::{Anchor, Shape};
mod controls;
pub(in crate::flow) use controls::encoding_controls;
#[cfg(test)]
mod default_tests;
mod render;

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Size,
    Width,
    Height,
    Text,
    Font,
    Color,
    Points,
    Margin,
    Angle,
    Speed,
    Fps,
    Cap,
    Name,
}
impl FieldKey for Field {
    fn numeric(self) -> bool {
        !matches!(
            self,
            Self::Text | Self::Font | Self::Color | Self::Angle | Self::Name
        )
    }
    fn left_aligned(self) -> bool {
        true
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Scan,
    Library,
    Tools,
    Edit,
    Select,
    Save,
    Run,
    Results,
    Compare,
}
type Panel = TextForm<Model, Field>;
struct Model {
    page: Page,
    quick: bool,
    height: Option<f32>,
    more: bool,
    rt: Option<&'static Runtime>,
    fields: [Editor; 13],
    plan: Plan,
    inherited: std::collections::HashSet<Uuid>,
    _subscription: gpui::Subscription,
    target: Show,
    folder: Option<PathBuf>,
    result_id: Uuid,
    logos: Vec<PathBuf>,
    active: usize,
    comparison: (usize, usize),
    note: Option<String>,
    progress: Progress,
    frames: Vec<Frame>,
    sample: Vec<Step>,
    pending: bool,
    refresh: Option<gpui::Task<()>>,
    report: Vec<Report>,
}
pub(super) fn publications(reports: &[Report], replace: bool) -> Results {
    let mut results = Results::default();
    for report in reports {
        let source = report
            .source
            .reference
            .identity()
            .filter(|_| replace)
            .map(|id| (report.source.path.clone(), id));
        for file in &report.files {
            if !file.receipt.matches_path(&file.path) {
                continue;
            }
            if file.reused {
                results
                    .prior
                    .push((file.path.clone(), Some(file.receipt.identity.clone())));
            } else {
                results.files.push(Publication {
                    source: source.clone(),
                    path: file.path.clone(),
                    bytes: file.after.bytes,
                });
            }
        }
    }
    results
}
impl Drop for Model {
    fn drop(&mut self) {
        self.progress.stop()
    }
}
impl Model {
    fn step(&self) -> &Step {
        &self.plan.steps[self.active]
    }
    fn change(&mut self) -> &mut Step {
        if self.step().tool != Tool::Crop {
            self.frames.clear();
        }
        self.note = None;
        &mut self.plan.steps[self.active]
    }
    fn valid(&self) -> bool {
        !self.pending
            && self.plan.validate().is_ok()
            && self.rt.is_some_and(|rt| {
                self.plan.steps.iter().all(|s| {
                    !matches!(s.tool, Tool::Convert | Tool::Compress)
                        || Encoding::from_step(s).available(&rt.encoders)
                })
            })
    }
    fn toggle_input(&mut self, key: Input) {
        Input::toggle(&mut self.change().inputs, key);
    }
    fn active_fields(&self) -> Vec<Field> {
        use Field::*;
        if self.page == Page::Save {
            return vec![Name];
        }
        if self.page != Page::Edit {
            return vec![];
        }
        let s = self.step();
        match s.tool {
            Tool::Resize => vec![Size],
            Tool::Crop if s.crop.shape == Shape::Pixels => vec![Width, Height],
            Tool::Watermark => {
                let mut v = vec![];
                if s.mark.logo.is_none() {
                    v.push(Text);
                    if self.more {
                        v.extend([Font, Points, Color])
                    }
                }
                if self.more {
                    v.extend([Margin, Angle])
                }
                v
            }
            Tool::Speed => vec![Speed],
            Tool::Fit => vec![Cap],
            Tool::Gif => vec![Size, Fps],
            _ => vec![],
        }
    }
}
fn message(e: &str) -> String {
    if let Some((key, details)) = e.split_once('|') {
        return format!("{} · {details}", tr(key));
    }
    if e.starts_with("video-")
        || e.starts_with("flow-")
        || e.starts_with("quick-")
        || e == "transfer-changed"
    {
        tr(e)
    } else {
        e.to_owned()
    }
}
pub(crate) fn open(
    view: &ShelfWindow,
    tool: Option<Tool>,
    window: &Window,
    cx: &mut Context<ShelfWindow>,
) {
    let Some(work_guard) = crate::updates::work(cx) else {
        return;
    };
    let selected = view.shelf.has_selection();
    let files: Vec<_> = view
        .shelf
        .items
        .iter()
        .filter(|i| !i.directory && is_video(&i.path))
        .map(|i| Clip::new(i.source(), !selected || i.selected))
        .collect();
    let logos = view
        .shelf
        .items
        .iter()
        .filter(|i| {
            i.path.extension().is_some_and(|e| {
                matches!(
                    e.to_string_lossy().to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "webp"
                )
            })
        })
        .map(|i| i.path.clone())
        .collect();
    ShelfWindow::inline(window, cx, Panel::size, move |w, cx| {
        let sources: Vec<_> = files.iter().map(|c| c.source.clone()).collect();
        let task = cx.background_spawn(async move {
            let _guard = work_guard;
            for s in sources {
                s.reference.remember(&s.path)
            }
            Runtime::get()
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v: &mut Panel, cx| match result {
                Ok(rt) => {
                    v.rt = Some(rt);
                    if let Some(t) = tool {
                        v.add(t, cx)
                    } else {
                        v.show(Page::Library, cx)
                    }
                }
                Err(e) => {
                    v.note = Some(e);
                    cx.notify()
                }
            });
        })
        .detach();
        let v = Panel::new(
            Model {
                page: Page::Scan,
                quick: tool.is_some(),
                height: None,
                more: false,
                rt: None,
                fields: Default::default(),
                inherited: Default::default(),
                _subscription: cx
                    .observe_global::<Store>(|v: &mut Panel, cx| v.refresh_defaults(cx)),
                plan: Plan {
                    files,
                    steps: vec![],
                },
                target: Show::Current,
                result_id: Uuid::new_v4(),
                folder: None,
                logos,
                active: 0,
                comparison: (0, 0),
                note: None,
                progress: Default::default(),
                frames: vec![],
                sample: vec![],
                pending: false,
                refresh: None,
                report: vec![],
            },
            cx,
        );
        w.focus(&v.focus, cx);
        v
    })
}
impl Fields<Field> for Panel {
    fn editor(&self, k: Field) -> &Editor {
        &self.fields[k as usize]
    }
    fn editor_mut(&mut self, k: Field) -> &mut Editor {
        &mut self.fields[k as usize]
    }
    fn focus_order(&self, _: &App) -> Vec<Field> {
        self.active_fields()
    }
    fn editing_disabled(&self) -> bool {
        self.pending || !matches!(self.page, Page::Edit | Page::Save)
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.back(w, cx)
    }
    fn submit(&mut self, k: Field, _: &mut Window, cx: &mut Context<Self>) {
        self.field = None;
        if k == Field::Name {
            self.save(cx)
        }
        cx.notify()
    }
    fn on_edit(&mut self, _: &mut Context<Self>) {
        use Field::*;
        let Some(k) = self.field else { return };
        if k == Name {
            return;
        }
        let value = self.editor(k).to_string();
        let n = super::super::ui::number(&value);
        let s = self.change();
        match k {
            Size => s.size = n.parse().unwrap_or_default(),
            Width => s.crop.width = n.parse().unwrap_or_default(),
            Height => s.crop.height = n.parse().unwrap_or_default(),
            Text => s.mark.text = value,
            Font => s.mark.font = value,
            Color => s.mark.color = value,
            Points => s.mark.points = n.parse().unwrap_or_default(),
            Margin => s.mark.margin = n.parse().unwrap_or(255),
            Angle => s.mark.angle = n.parse().unwrap_or(999),
            Speed => s.speed = n.parse().unwrap_or_default(),
            Fps => s.fps = n.parse().unwrap_or_default(),
            Cap => s.target_kb = n.parse().unwrap_or_default(),
            Name => (),
        }
    }
}
impl Panel {
    fn size(&self, _: &App) -> gpui::Size<gpui::Pixels> {
        gpui::size(px(408.), px(self.height.unwrap_or(240.)))
    }
    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.pending {
            self.progress.stop()
        }
        self.field = None;
        self.cancel_drag();
        self.scroll.set_offset(Default::default());
        self.page = page;
        self.note = None;
        self.frames.clear();
        self.pending = false;
        self.height = None;
        cx.notify()
    }
    fn add(&mut self, t: Tool, cx: &mut Context<Self>) {
        let mut s = Step::new(t);
        if t == Tool::Gif {
            s.size = 480
        }
        if let Some(params) = cx.global::<Store>().library.video.encoding(t) {
            params.apply(&mut s);
            self.inherited.insert(s.id);
        }
        self.plan.append(s);
        self.edit(self.plan.steps.len() - 1, cx)
    }
    fn set_encoding(&mut self, value: Encoding, cx: &mut Context<Self>) {
        let id = self.step().id;
        self.inherited.remove(&id);
        self.field = None;
        value.apply(self.change());
        cx.notify();
    }
    fn sync_inherited(&mut self, cx: &App) -> bool {
        let lib = &cx.global::<Store>().library.video;
        let model = &mut self.model;
        let mut changed = false;
        for s in &mut model.plan.steps {
            if model.inherited.contains(&s.id)
                && let Some(value) = lib.encoding(s.tool)
                && value != Encoding::from_step(s)
            {
                value.apply(s);
                changed = true;
            }
        }
        changed
    }
    fn refresh_defaults(&mut self, cx: &mut Context<Self>) {
        if matches!(self.page, Page::Run | Page::Results | Page::Compare) {
            return;
        }
        if self.sync_inherited(cx) {
            if self.pending {
                self.progress.stop();
                self.pending = false
            }
            self.frames.clear();
            self.note = None;
        }
        cx.notify()
    }
    fn load_preset(&mut self, recipe: &Recipe) {
        self.inherited.clear();
        self.plan.load(recipe)
    }
    fn edit(&mut self, n: usize, cx: &mut Context<Self>) {
        if matches!(self.page, Page::Results | Page::Compare) {
            self.sync_inherited(cx);
        }
        self.active = n;
        self.more = false;
        let s = self.step();
        let m = &s.mark;
        let inputs = [
            s.size.to_string(),
            s.crop.width.to_string(),
            s.crop.height.to_string(),
            m.text.clone(),
            m.font.clone(),
            m.color.clone(),
            m.points.to_string(),
            m.margin.to_string(),
            m.angle.to_string(),
            s.speed.to_string(),
            s.fps.to_string(),
            s.target_kb.to_string(),
        ];
        for (i, value) in inputs.into_iter().enumerate() {
            self.fields[i] = value.into()
        }
        self.show(Page::Edit, cx);
        if matches!(self.step().tool, Tool::Crop | Tool::Watermark | Tool::Gif) && self.valid() {
            self.preview(cx)
        }
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.page == Page::Run {
            self.progress.stop();
            cx.notify();
            return;
        }
        match self.page {
            Page::Compare => self.show(Page::Results, cx),
            Page::Select | Page::Save | Page::Results | Page::Tools
                if !self.plan.steps.is_empty() =>
            {
                self.edit(self.active, cx)
            }
            Page::Edit if !self.quick => {
                self.inherited.clear();
                self.plan.steps.clear();
                self.show(Page::Library, cx)
            }
            Page::Tools => self.show(Page::Library, cx),
            _ => {
                if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    view.update(cx, |v, cx| v.restore_shelf(w, cx))
                }
            }
        }
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.fields[Field::Name as usize].trim().to_owned();
        if name.is_empty() || name.len() > 100 || self.plan.validate().is_err() {
            self.note = Some(INVALID.into());
            cx.notify();
            return;
        }
        let lib = &cx.global::<Store>().library.video;
        if lib.presets.contains_key(&name) {
            self.note = Some("video-duplicate".into());
            cx.notify();
            return;
        }
        if cx
            .global_mut::<Store>()
            .update(|store| {
                store.video.presets.insert(name, self.plan.recipe());
            })
            .is_err()
        {
            self.note = Some("flow-store-error".into());
            cx.notify()
        } else {
            self.quick = false;
            self.inherited.clear();
            self.plan.steps.clear();
            self.show(Page::Library, cx);
            self.note = Some("flow-saved".into())
        }
    }
    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let response = crate::transfer::choose_folder(w, cx, "arc-destination");
        self.pending = true;
        cx.spawn(async move |this, cx| {
            let folder = response.await;
            let _ = this.update(cx, |v, cx| {
                v.pending = false;
                match folder {
                    Ok(Some(dir)) => v.folder = Some(dir),
                    Err(e) => v.note = Some(e),
                    _ => (),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn start(&mut self, retry: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Run || !self.valid() {
            return;
        }
        let (Some(rt), Ok(tasks)) = (self.rt, self.plan.tasks()) else {
            return;
        };
        let Some(work_guard) = crate::updates::work(cx) else {
            return;
        };
        let prior = if retry {
            std::mem::take(&mut self.report)
        } else {
            self.result_id = Uuid::new_v4();
            self.report.clear();
            vec![]
        };
        let previous = retry.then(|| {
            prior
                .iter()
                .flat_map(|r| r.files.iter().map(|f| f.path.clone()))
                .collect()
        });
        let delivery = self
            .target
            .delivery(self.folder.as_deref(), false, None, false);
        self.progress = Progress::default();
        let p = self.progress.clone();
        self.show(Page::Run, cx);
        let job = cx.background_spawn(async move {
            let result = batch::run(rt, tasks, &delivery, &p, prior);
            (result, work_guard)
        });
        cx.spawn_in(w, async move |this, cx| {
            let (reports, _work) = job.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    let mut results = publications(&reports, v.quick);
                    results.new_shelf = Some(v.result_id);
                    view.update(cx, |owner, cx| {
                        results.publish_after(previous, v.target, owner, w, cx)
                    })
                }
                v.report = reports;
                v.show(Page::Results, cx)
            });
        })
        .detach()
    }
    fn use_result(
        &mut self,
        n: usize,
        index: usize,
        compare: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Results || self.pending {
            return;
        }
        let Some(file) = self.report.get(n).and_then(|r| r.files.get(index)) else {
            return;
        };
        let Some(guard) = crate::updates::work(cx) else {
            return;
        };
        let receipt = file.receipt.clone();
        let path = file.path.clone();
        self.progress = Progress::default();
        let p = self.progress.clone();
        self.pending = true;
        cx.notify();
        let ticket = p.cancel.clone();
        let work = cx.background_spawn(async move {
            let _guard = guard;
            receipt.verify(&path, &p)
        });
        cx.spawn_in(w, async move |this, cx| {
            let validated = work.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if v.page != Page::Results
                    || !v.pending
                    || !Arc::ptr_eq(&v.progress.cancel, &ticket)
                {
                    return;
                }
                v.pending = false;
                cx.notify();
                if v.progress.check().is_err() {
                    return;
                }
                let file = &v.report[n].files[index];
                if validated.is_err() || !file.receipt.matches_path(&file.path) {
                    if let Some(view) = w.root::<ShelfWindow>().flatten() {
                        view.update(cx, |owner, cx| {
                            Results::withdraw(
                                v.target,
                                Some(v.result_id),
                                vec![file.path.clone()],
                                owner,
                                cx,
                            )
                        });
                    }
                    v.report[n].invalidate(index);
                } else if compare {
                    let source = v.report[n].source.clone();
                    let after = Source {
                        path: file.path.clone(),
                        content: Default::default(),
                        reference: Default::default(),
                        directory: false,
                    };
                    v.comparison = (n, index);
                    v.show(Page::Compare, cx);
                    v.images(vec![(source, vec![]), (after, vec![])], cx);
                } else if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    view.update(cx, |_, cx| {
                        ShelfWindow::show_files(vec![file.path.clone()], cx)
                    })
                }
            });
        })
        .detach()
    }
    fn preview(&mut self, cx: &mut Context<Self>) {
        if let Some(sample) = self.plan.sample(self.active) {
            self.images(vec![sample], cx)
        }
    }
    fn images(&mut self, inputs: Vec<(Source, Vec<Step>)>, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let Some(work_guard) = crate::updates::work(cx) else {
            return;
        };
        self.progress = Progress {
            sample: true,
            ..Default::default()
        };
        let p = self.progress.clone();
        let rt = self.rt.unwrap();
        self.pending = true;
        if self.step().tool != Tool::Crop {
            self.frames.clear();
        }
        self.note = None;
        self.sample = self.plan.steps.clone();
        cx.notify();
        let ticket = p.cancel.clone();
        let job = cx.background_spawn(async move {
            let _guard = work_guard;
            inputs
                .into_iter()
                .map(|(s, chain)| batch::preview(rt, &s, &chain, &p))
                .collect::<Result<Vec<_>>>()
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |v, cx| {
                if !Arc::ptr_eq(&v.progress.cancel, &ticket) || !v.pending {
                    return;
                }
                v.pending = false;
                match result {
                    Ok(frames) => v.frames = frames,
                    Err(e) => v.note = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
}
#[cfg(test)]
#[gpui::test]
fn shelf_video_actions_use_inline_panel_and_honor_selection(cx: &mut gpui::TestAppContext) {
    use crate::ShelfAction;
    let Some(rt) = super::tests::rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let path = super::tests::fixture(rt, d.path());
    let second = d.path().join("second.mp4");
    fs::copy(&path, &second).unwrap();
    cx.update(|cx| super::super::ui::install(cx, d.path().join("flows.json")));
    for t in Tool::ALL {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            owner.update(cx, |v, cx| {
                v.shelf.add(&[path.clone(), second.clone()]);
                v.shelf.items[1].selected = true;
                v.perform(ShelfAction::Video(t), window, cx)
            })
        });
        w.run_until_parked();
        w.update(|window, cx| {
            let panel = owner.read(cx).panel::<Panel>();
            panel.update(cx, |v, cx| {
                assert!(v.page == Page::Edit && v.quick);
                assert_eq!(v.plan.steps.len(), 1);
                assert_eq!(v.step().tool, t);
                assert_eq!(v.size(cx).width, px(408.));
                assert_eq!(v.step().inputs.len(), 1);
                assert_eq!(v.plan.sample(0).unwrap().0.path, second);
                if matches!(t, Tool::Watermark | Tool::Crop | Tool::Gif) {
                    assert!(!v.frames.is_empty(), "{:?} {:?}", t, v.note)
                }
                if t == Tool::Speed {
                    v.field = Some(Field::Speed);
                    for n in ["200", "75"] {
                        v.fields[Field::Speed as usize] = n.to_owned().into();
                        v.on_edit(cx)
                    }
                    assert_eq!(v.step().speed, 75);
                }
                if t == Tool::Mute {
                    v.start(false, window, cx)
                }
            });
        });
        if t == Tool::Mute {
            w.run_until_parked();
            w.update(|_, cx| {
                let panel = owner.read(cx).panel::<Panel>();
                let v = panel.read(cx);
                assert!(v.page == Page::Results);
                let file = &v.report[0].files[0];
                assert_eq!(file.after.count("audio"), 0);
                let items = &owner.read(cx).shelf.items;
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].path, path);
                assert!(!items[0].selected);
                assert_eq!(items[1].path, file.path);
                assert!(items[1].selected && items[1].available());
                assert!(items[1].source().checked_metadata().is_ok());
                assert_eq!(fs::read(&second).unwrap(), fs::read(&path).unwrap());
            });
        }
        w.update(|win, _| win.remove_window());
        drop(owner);
        cx.run_until_parked();
    }
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn video_quick_delivery_picker_and_selected_new_shelf(cx: &mut gpui::TestAppContext) {
    let Some(rt) = super::tests::rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let path = super::tests::fixture(rt, d.path());
    let dir = d.path().join("chosen");
    fs::create_dir(&dir).unwrap();
    cx.update(|cx| super::super::ui::install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&path));
            open(v, Some(Tool::Mute), w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    assert!(w.debug_bounds("flow-add").is_none());
    assert!(w.debug_bounds("arc-destination").is_none());
    panel.update(w, |v, cx| {
        v.target = Show::Manager;
        cx.notify()
    });
    w.run_until_parked();
    assert!(w.debug_bounds("arc-destination").is_some());
    panel.update(w, |v, cx| {
        assert!(v.valid());
        v.folder = Some(dir.clone());
        let target = v.target.delivery(v.folder.as_deref(), false, None, false);
        let result = batch::run(
            rt,
            v.plan.tasks().unwrap(),
            &target,
            &Progress::default(),
            vec![],
        );
        assert!(result[0].files[0].path.starts_with(&dir));
        v.target = Show::New;
        cx.notify();
    });
    w.run_until_parked();
    assert!(w.debug_bounds("arc-destination").is_none());
    w.update(|w, cx| panel.update(cx, |v, cx| v.start(false, w, cx)));
    w.run_until_parked();
    w.update(|_, cx| {
        let p = panel.read(cx);
        let output = &p.report[0].files[0].path;
        assert_eq!(output.parent(), Some(d.path()));
        assert_eq!(owner.read(cx).shelf.items[0].path, path);
        assert!(
            cx.windows()
                .into_iter()
                .filter_map(|h| h.downcast::<ShelfWindow>())
                .filter_map(|h| h.read(cx).ok())
                .any(|v| v.history_id == p.result_id
                    && v.shelf.items.len() == 1
                    && v.shelf.items[0].selected
                    && v.shelf.items[0].available()
                    && &v.shelf.items[0].path == output)
        );
    });
}
#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn desktop_last_invalid_result_is_not_an_implicit_drag(cx: &mut gpui::TestAppContext) {
    check_last_result(cx, "video-compare");
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn desktop_show_file_only_result(cx: &mut gpui::TestAppContext) {
    check_last_result(cx, "video-reveal");
}

#[cfg(all(test, debug_assertions))]
fn check_last_result(cx: &mut gpui::TestAppContext, action: &'static str) {
    let Some(rt) = super::tests::rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let source = super::tests::fixture(rt, d.path());
    let original = fs::read(&source).unwrap();
    cx.update(|cx| super::super::ui::install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&source));
            open(v, Some(Tool::Mute), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.update(|w, cx| {
        panel.update(cx, |p, cx| {
            p.target = Show::New;
            p.start(false, w, cx)
        })
    });
    w.run_until_parked();
    let id = panel.read_with(w, |p, _| p.result_id);
    let output = panel.read_with(w, |p, _| p.report[0].files[0].path.clone());
    w.update(|_, cx| {
        assert!(super::super::ui::present::with_shelf(id, cx, |v, _, _| {
            assert_eq!(v.shelf.items.len(), 1);
            assert_eq!(v.shelf.selection_count(), 1);
            assert!(crate::transfer::Batch::for_drag(&v.shelf).contains(&output));
        }));
    });

    // Keep length and file identity, change the bytes in the disposable result.
    let expected = fs::read(&output).unwrap();
    let mut edited = expected.clone();
    edited[0] ^= 1;
    fs::write(&output, &edited).unwrap();
    form::click(w, action);
    w.run_until_parked();
    panel.read_with(w, |p, _| {
        assert!(p.report[0].files.is_empty());
        assert_eq!(p.report[0].missing, vec![0]);
    });
    let assert_withdrawn = |cx: &mut App| {
        assert!(super::super::ui::present::with_shelf(id, cx, |v, _, _| {
            assert_eq!(v.shelf.selection_count(), 0);
            let batch = v.shelf.batch().iter().any(|s| s.path == output);
            let drag = crate::transfer::Batch::for_drag(&v.shelf).contains(&output);
            assert!(
                !batch && !drag,
                "withdrawn result in batch={batch}, drag={drag}"
            );
        }));
    };
    w.update(|_, cx| assert_withdrawn(cx));

    fs::write(&output, &expected).unwrap();
    let restored = fs::metadata(&output).unwrap().modified().unwrap();
    form::click(w, "flow-retry");
    w.run_until_parked();
    panel.read_with(w, |p, _| {
        assert_eq!(p.result_id, id);
        assert_eq!(p.report[0].error, None);
        let files = &p.report[0].files;
        assert_eq!(files.len(), 1);
        assert!(files[0].reused && files[0].path == output);
    });
    w.update(|_, cx| {
        assert!(super::super::ui::present::with_shelf(id, cx, |v, _, _| {
            assert_eq!(v.shelf.items.len(), 1);
            assert!(!v.shelf.items[0].withdrawn);
            assert_eq!(v.shelf.batch_paths(), vec![(output.clone(), false)]);
            assert!(crate::transfer::Batch::for_drag(&v.shelf).contains(&output));
        }));
    });
    assert_eq!(fs::metadata(&output).unwrap().modified().unwrap(), restored);
    assert_eq!(fs::read(&output).unwrap(), expected);
    fs::write(&output, &edited).unwrap();
    form::click(w, action);
    w.run_until_parked();
    w.update(|_, cx| assert_withdrawn(cx));

    // Force a failed retry by changing the source title in place.
    let mut changed = original.clone();
    let at = changed.windows(4).rposition(|b| b == b"Demo").unwrap();
    changed[at..at + 4].copy_from_slice(b"Edit");
    fs::write(&source, &changed).unwrap();
    form::click(w, "flow-retry");
    w.run_until_parked();
    panel.read_with(w, |p, _| {
        assert_eq!(p.report[0].error.as_deref(), Some("transfer-changed"));
        assert!(p.report[0].files.is_empty());
    });
    w.update(|_, cx| assert_withdrawn(cx));
    assert_eq!(fs::read(&output).unwrap(), edited);

    fs::write(&source, &original).unwrap();
    form::click(w, "flow-retry");
    w.run_until_parked();
    let rebuilt = panel.read_with(w, |p, _| {
        assert!(p.report[0].error.is_none());
        assert_eq!(p.report[0].files.len(), 1);
        p.report[0].files[0].path.clone()
    });
    assert_ne!(rebuilt, output);
    w.update(|_, cx| {
        assert!(super::super::ui::present::with_shelf(id, cx, |v, _, _| {
            let drag = crate::transfer::Batch::for_drag(&v.shelf);
            assert_eq!(drag.len(), 1);
            assert!(drag.contains(&rebuilt));
            assert!(!drag.contains(&output));
        }));
    });
    assert_eq!(fs::read(&output).unwrap(), edited);
    assert_eq!(fs::read(&source).unwrap(), original);
    w.update(|win, _| win.remove_window());
    drop(owner);
    cx.run_until_parked();
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn retry_actions_only_target_verified_video_outputs(cx: &mut gpui::TestAppContext) {
    let Some(rt) = super::tests::rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let source = super::tests::fixture(rt, d.path());
    let original = fs::read(&source).unwrap();
    cx.update(|cx| super::super::ui::install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&source));
            open(v, Some(Tool::Mute), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.update(|w, cx| {
        panel.update(cx, |p, cx| {
            p.target = Show::New;
            p.start(false, w, cx)
        })
    });
    w.run_until_parked();
    let id = panel.read_with(w, |p, _| p.result_id);
    let extra = d.path().join("unrelated.txt");
    fs::write(&extra, "keep selected").unwrap();
    w.update(|_, cx| {
        assert!(super::super::ui::present::with_shelf(id, cx, |v, _, _| {
            v.shelf.add(std::slice::from_ref(&extra));
            v.shelf
                .items
                .iter_mut()
                .find(|i| i.path == extra)
                .unwrap()
                .selected = true;
        }));
    });
    form::click(w, "video-compare");
    w.update(|w, cx| {
        panel.update(cx, |p, cx| {
            assert!(p.page == Page::Compare && p.frames.len() == 2);
            p.back(w, cx)
        })
    });
    w.run_until_parked();
    for action in ["video-compare", "video-reveal"] {
        let output = panel.read_with(w, |p, _| p.report[0].files[0].path.clone());
        let mut foreign = fs::read(&output).unwrap();
        foreign[0] ^= 1;
        fs::write(&output, &foreign).unwrap();
        form::click(w, action);
        assert!(w.debug_bounds("video-compare").is_none());
        assert!(w.debug_bounds("video-reveal").is_none());
        panel.read_with(w, |p, _| {
            assert!(p.page == Page::Results && !p.pending);
            assert!(p.report[0].files.is_empty());
            assert_eq!(p.report[0].missing, vec![0]);
        });
        // Check before Retry. A later successful rebuild can mask a stale selection.
        let check_selection = |cx: &mut App| {
            assert!(super::super::ui::present::with_shelf(
                id,
                cx,
                |shelf, _, _| {
                    assert!(
                        !shelf
                            .shelf
                            .items
                            .iter()
                            .any(|i| i.path == output && i.selected),
                        "an invalidated output is still selected and available"
                    );
                    assert_eq!(shelf.shelf.selection_count(), 1);
                    assert!(
                        shelf
                            .shelf
                            .items
                            .iter()
                            .any(|i| i.path == extra && i.selected)
                    );
                }
            ));
        };
        w.run_until_parked();
        w.update(|_, cx| check_selection(cx));
        if action == "video-compare" {
            let mut changed = original.clone();
            let at = changed.windows(4).rposition(|b| b == b"Demo").unwrap();
            changed[at..at + 4].copy_from_slice(b"Edit");
            fs::write(&source, &changed).unwrap();
            form::click(w, "flow-retry");
            panel.read_with(w, |p, _| {
                assert_eq!(p.report[0].error.as_deref(), Some("transfer-changed"));
                assert!(p.report[0].files.is_empty());
                assert_eq!(p.report[0].missing, vec![0]);
            });
            w.update(|_, cx| check_selection(cx));
            assert_eq!(fs::read(&output).unwrap(), foreign);
            fs::write(&source, &original).unwrap();
        }
        form::click(w, "flow-retry");
        w.update(|_, cx| {
            let p = panel.read(cx);
            let r = &p.report[0];
            assert!(r.error.is_none() && r.missing.is_empty());
            assert_eq!(r.files.len(), 1);
            let rebuilt = &r.files[0];
            assert_ne!(rebuilt.path, output);
            assert_eq!(rebuilt.after.count("audio"), 0);
            let shelves: Vec<_> = cx
                .windows()
                .into_iter()
                .filter_map(|h| h.downcast::<ShelfWindow>())
                .filter_map(|h| h.read(cx).ok())
                .filter(|s| s.history_id == id)
                .collect();
            assert_eq!(shelves.len(), 1);
            let shelf = &shelves[0].shelf;
            assert_eq!(shelf.selection_count(), 2);
            assert!(shelf.items.iter().any(|i| i.path == extra && i.selected));
            assert!(shelf.items.iter().any(|i| i.selected
                && i.path == rebuilt.path
                && i.source().checked_metadata().is_ok()));
        });
        assert!(
            w.debug_bounds("video-compare").is_some() && w.debug_bounds("video-reveal").is_some()
        );
        assert_eq!(fs::read(output).unwrap(), foreign);
        assert_eq!(fs::read(&source).unwrap(), original);
    }
}
#[cfg(test)]
#[gpui::test]
fn workflow_picker_changes_only_the_active_node(cx: &mut gpui::TestAppContext) {
    let Some(rt) = super::tests::rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let a = super::tests::fixture(rt, d.path());
    let b = d.path().join("b.mp4");
    fs::copy(&a, &b).unwrap();
    cx.update(|cx| super::super::ui::install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[a.clone(), b.clone()]);
            v.shelf.items[0].selected = true;
            open(v, None, w, cx)
        })
    });
    w.run_until_parked();
    w.update(|_, cx| {
        let panel = owner.read(cx).panel::<Panel>();
        panel.update(cx, |p, cx| {
            p.add(Tool::Resize, cx);
            let first = p.step().clone();
            p.add(Tool::Mute, cx);
            let output = p.step().inputs[0];
            p.toggle_input(output);
            let b_key = p.plan.files[1].key;
            p.toggle_input(b_key);
            assert!(p.valid());
            assert_eq!(p.plan.steps[0], first);
            assert_eq!(p.plan.sample(1).unwrap().0.path, b);
            p.toggle_input(output);
            assert!(p.valid());
            assert_eq!(p.plan.steps[0], first);
            assert_eq!(p.step().inputs.len(), 2);
        })
    })
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn bulk_video_picker_preserves_other_sources(cx: &mut gpui::TestAppContext) {
    let Some(rt) = super::tests::rt() else { return };
    let dir = tempfile::tempdir().unwrap();
    let a = super::tests::fixture(rt, dir.path());
    let b = dir.path().join("B.mp4");
    fs::copy(&a, &b).unwrap();
    cx.update(|cx| super::super::ui::install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[a, b]);
            open(v, Some(Tool::Resize), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "quick-change");
    form::click(w, "bulk-clear");
    panel.read_with(w, |p, _| assert!(p.step().inputs.is_empty() && !p.valid()));
    form::click(w, "bulk-select");
    panel.update(w, |p, cx| {
        assert_eq!(p.step().inputs.len(), 2);
        let first = p.step().clone();
        p.quick = false;
        p.add(Tool::Mute, cx);
        let outputs = p.step().inputs.clone();
        let shelf = crate::flow::InputGroup::new(
            None,
            p.plan.choices(1, Tool::Mute).into_iter().map(|i| i.key),
        );
        shelf.apply(&mut p.change().inputs, true);
        assert_eq!(p.step().inputs.len(), 4);
        shelf.apply(&mut p.change().inputs, false);
        assert_eq!(p.step().inputs, outputs);
        assert_eq!(p.plan.steps[0], first);
    });
}
