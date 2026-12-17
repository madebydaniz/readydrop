use super::super::recipes::Store;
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
    files: Vec<(Source, bool)>,
    logos: Vec<PathBuf>,
    steps: Vec<Step>,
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
impl Drop for Model {
    fn drop(&mut self) {
        self.progress.stop()
    }
}
impl Model {
    fn step(&self) -> &Step {
        &self.steps[self.active]
    }
    fn change(&mut self) -> &mut Step {
        if self.step().tool != Tool::Crop {
            self.frames.clear();
        }
        self.note = None;
        &mut self.steps[self.active]
    }
    fn inputs(&self) -> Vec<Source> {
        self.files
            .iter()
            .filter(|(_, on)| *on)
            .map(|(f, _)| f.clone())
            .collect()
    }
    fn valid(&self) -> bool {
        self.rt.is_some()
            && self.files.iter().any(|(_, on)| *on)
            && batch::validate(&self.steps).is_ok()
            && !self.pending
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
    let selected = view.shelf.selection_count() > 0;
    let files: Vec<_> = view
        .shelf
        .items
        .iter()
        .filter(|i| is_video(&i.path))
        .map(|i| (i.source(), !selected || i.selected))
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
        let sources: Vec<_> = files.iter().map(|(s, _)| s.clone()).collect();
        let task = cx.background_spawn(async move {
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
                files,
                logos,
                steps: vec![],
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
        if let Some(e) = self.rt.and_then(|r| r.encoders.first()) {
            s.output = e.codec.into()
        }
        s.from = self
            .steps
            .len()
            .checked_sub(1)
            .filter(|n| self.steps[*n].tool != Tool::Gif);
        self.steps.push(s);
        self.edit(self.steps.len() - 1, cx)
    }
    fn edit(&mut self, n: usize, cx: &mut Context<Self>) {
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
            Page::Select | Page::Save | Page::Results | Page::Tools if !self.steps.is_empty() => {
                self.edit(self.active, cx)
            }
            Page::Edit if !self.quick => {
                self.steps.clear();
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
        if name.is_empty() || name.len() > 100 || batch::validate(&self.steps).is_err() {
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
                store.video.presets.insert(name, self.steps.clone());
            })
            .is_err()
        {
            self.note = Some("flow-store-error".into());
            cx.notify()
        } else {
            self.quick = false;
            self.steps.clear();
            self.show(Page::Library, cx);
            self.note = Some("flow-saved".into())
        }
    }
    fn start(&mut self, retry: bool, cx: &mut Context<Self>) {
        if !self.valid() || self.page == Page::Run {
            return;
        }
        let sources = if retry {
            let mut retry = vec![];
            self.report.retain(|r| {
                if r.error.is_some() {
                    retry.push(r.source.clone());
                    false
                } else {
                    true
                }
            });
            retry
        } else {
            self.report.clear();
            self.inputs()
        };
        let steps = self.steps.clone();
        let rt = self.rt.unwrap();
        self.progress = Progress::default();
        let p = self.progress.clone();
        self.show(Page::Run, cx);
        let job = cx.background_spawn(async move { batch::run(rt, sources, &steps, &p) });
        cx.spawn(async move |this, cx| {
            let report = job.await;
            let _ = this.update(cx, |v, cx| {
                v.report.extend(report);
                v.show(Page::Results, cx)
            });
        })
        .detach()
    }
    fn preview(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.inputs().into_iter().next() else {
            return;
        };
        let s = self.step();
        let mut chain = self.steps[..=self.active].to_vec();
        if s.tool == Tool::Crop {
            chain.truncate(s.from.map_or(0, |n| n + 1))
        }
        self.images(vec![(source, chain)], cx)
    }
    fn images(&mut self, inputs: Vec<(Source, Vec<Step>)>, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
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
        self.sample = self.steps.clone();
        cx.notify();
        let ticket = p.cancel.clone();
        let job = cx.background_spawn(async move {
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
        w.update(|_, cx| {
            let panel = owner.read(cx).panel::<Panel>();
            panel.update(cx, |v, cx| {
                assert!(v.page == Page::Edit && v.quick);
                assert_eq!(v.steps.len(), 1);
                assert_eq!(v.step().tool, t);
                assert_eq!(v.size(cx).width, px(408.));
                assert_eq!(v.inputs().len(), 1);
                assert_eq!(v.inputs()[0].path, second);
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
                    v.start(false, cx)
                }
            });
        });
        if t == Tool::Mute {
            w.run_until_parked();
            w.update(|_, cx| {
                let panel = owner.read(cx).panel::<Panel>();
                let v = panel.read(cx);
                assert!(v.page == Page::Results);
                assert_eq!(v.report[0].files[0].after.count("audio"), 0);
            });
        }
    }
}
