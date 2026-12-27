use gpui::{
    App, Bounds, ImageSource, MouseButton, MouseMoveEvent, Pixels, RenderImage, canvas, div, img,
    prelude::*, px, rgb, rgba,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

type Rect = [u32; 4];
type Point = [u32; 2];

pub(crate) type RegionId = (usize, usize);
pub(crate) enum Edit {
    Select(RegionId),
    Set(Option<RegionId>, Rect),
}
#[derive(Clone, Copy)]
enum Gesture {
    Draw(Point, Option<RegionId>),
    Move(Point, RegionId, Rect),
    Resize(RegionId, Rect, usize),
}

fn corners([l, t, r, b]: Rect) -> [Point; 4] {
    [[l, t], [r, t], [l, b], [r, b]]
}

fn location(position: [f32; 2], extent: [f32; 2], size: Point) -> Point {
    std::array::from_fn(|i| {
        ((position[i] / extent[i]).clamp(0., 1.) * size[i] as f32).round() as u32
    })
}
impl Gesture {
    fn begin(
        start: Point,
        scale: f32,
        selected: Option<RegionId>,
        regions: &[(Rect, RegionId)],
    ) -> Self {
        let [x, y] = start;
        if let Some(id) = selected
            && let Some(&(rect, _)) = regions.iter().find(|(_, key)| *key == id)
        {
            let [l, t, r, b] = rect;
            let within = |a: u32, b: u32, extent: u32| {
                (a.abs_diff(b) as f32 * scale) <= 6.
                    && (a.abs_diff(b) as f32) < extent as f32 * 0.45
            };
            if let Some(corner) = corners(rect)
                .iter()
                .position(|&[a, bottom]| within(x, a, r - l) && within(y, bottom, b - t))
            {
                return Self::Resize(id, rect, corner);
            }
            if l <= x && x < r && t <= y && y < b {
                return Self::Move(start, id, rect);
            }
        }
        for &(rect @ [l, t, r, b], id) in regions.iter().rev() {
            if l <= x && x < r && t <= y && y < b {
                return Self::Move(start, id, rect);
            }
        }
        Self::Draw(start, None)
    }

    fn id(self) -> Option<RegionId> {
        match self {
            Self::Draw(_, id) => id,
            Self::Move(_, id, _) | Self::Resize(id, _, _) => Some(id),
        }
    }

    fn bounds(&self, [a, b]: Point, size: Point) -> Option<Rect> {
        match *self {
            Self::Move([x, y], _, [l, t, r, d]) => {
                let u = l
                    .saturating_add_signed(a as i32 - x as i32)
                    .min(size[0] - (r - l));
                let v = t
                    .saturating_add_signed(b as i32 - y as i32)
                    .min(size[1] - (d - t));
                Some([u, v, u + r - l, v + d - t])
            }
            Self::Resize(_, mut rect, corner) => {
                if corner & 1 == 0 {
                    rect[0] = a.min(rect[2] - 1)
                } else {
                    rect[2] = a.clamp(rect[0] + 1, size[0])
                }
                if corner & 2 == 0 {
                    rect[1] = b.min(rect[3] - 1)
                } else {
                    rect[3] = b.clamp(rect[1] + 1, size[1])
                }
                Some(rect)
            }
            Self::Draw([x, y], _) if x != a && y != b => {
                Some([x.min(a), y.min(b), x.max(a), y.max(b)])
            }
            Self::Draw(..) => None,
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Position {
    pub zoom: u32,
    scroll: gpui::ScrollHandle,
    reveal: Cell<Option<Rect>>,
}
impl Position {
    pub fn reveal(&self, r: Rect) {
        self.reveal.set(Some(r))
    }
}
// Fit depends on the window. Zoom and scroll belong to each image.
#[derive(Default)]
pub(crate) struct Viewport(Rc<Cell<[f32; 2]>>);

impl Viewport {
    pub fn measure(&self) -> impl IntoElement + use<> {
        let viewport = self.0.clone();
        canvas(
            move |b, window, _| {
                let s = [b.size.width.as_f32(), b.size.height.as_f32()];
                if s[0] > 0. && s[1] > 0. && viewport.replace(s) != s {
                    // A notification during prepaint can be consumed by this same draw.
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Pending,
    Before,
    After,
}

pub(crate) struct RegionPreview {
    frame: Arc<RenderImage>,
    size: Point,
    full_resolution: bool,
}
impl RegionPreview {
    pub fn new(preview: image::RgbaImage, size: Point) -> Self {
        Self {
            full_resolution: preview.dimensions() == (size[0], size[1]),
            frame: Regions::frame(preview),
            size,
        }
    }
}

struct PaintedMasks {
    zoom: u32,
    boxes: Vec<Rect>,
}

pub(crate) struct Regions {
    image: Arc<RenderImage>,
    full_resolution: bool,
    size: Point,
    drag: Rc<Cell<Option<Gesture>>>,
    painted: Rc<RefCell<Option<PaintedMasks>>>,
    pub position: Position,
}
impl Regions {
    pub fn frame(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
        for p in pixels.pixels_mut() {
            p.0.swap(0, 2)
        }
        Arc::new(RenderImage::new([image::Frame::new(pixels)]))
    }

    pub fn new(preview: &RegionPreview) -> Self {
        Self {
            image: preview.frame.clone(),
            full_resolution: preview.full_resolution,
            size: preview.size,
            drag: Rc::default(),
            painted: Rc::default(),
            position: Position::default(),
        }
    }
    pub fn needs_detail(&self) -> bool {
        !self.full_resolution && self.position.zoom > 0
    }

    pub fn shows_masks(&self, boxes: impl Iterator<Item = Rect>) -> bool {
        !self.needs_detail()
            && self
                .painted
                .borrow()
                .as_ref()
                .is_some_and(|p| p.zoom == self.position.zoom && boxes.eq(p.boxes.iter().copied()))
    }

    pub fn set_detail(&mut self, frame: Arc<RenderImage>) {
        self.image = frame;
        self.full_resolution = true;
    }

    pub fn view<F: Fn(Edit, &mut gpui::Window, &mut App) -> Option<RegionId> + 'static>(
        &self,
        regions: Vec<(Rect, RegionId)>,
        mode: Mode,
        selected: Option<RegionId>,
        viewport: &Viewport,
        change: F,
    ) -> impl IntoElement + use<F> {
        let size = self.size;
        let pos = &self.position;
        let [vw, vh] = viewport.0.get();
        let scale = if pos.zoom == 0 {
            (vw.max(1.) / size[0] as f32).min(vh.max(1.) / size[1] as f32)
        } else {
            pos.zoom as f32
        };
        let width = size[0] as f32 * scale;
        let height = size[1] as f32 * scale;
        if vw > 0.
            && vh > 0.
            && let Some([l, t, r, b]) = pos.reveal.take()
        {
            let x = (vw - (l + r) as f32 * scale) * 0.5;
            let y = (vh - (t + b) as f32 * scale) * 0.5;
            pos.scroll
                .set_offset(gpui::point(px(x.min(0.)), px(y.min(0.))));
        }
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        let point = move |p: gpui::Point<Pixels>| {
            let b = bounds.get();
            location(
                [(p.x - b.left()).into(), (p.y - b.top()).into()],
                [b.size.width.into(), b.size.height.into()],
                size,
            )
        };
        let draw = point.clone();
        let start = self.drag.clone();
        let drag = start.clone();
        let id = if mode == Mode::Pending {
            "region-pending"
        } else {
            "region-editor"
        };
        let mut area = div()
            .id(id)
            .debug_selector(move || id.into())
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .bg(rgb(0x696b70))
            .child(img(ImageSource::Render(self.image.clone())).size_full());
        for ([x, y, r, d], index) in &regions {
            let active = selected == Some(*index);
            let overlay = div()
                .absolute()
                .left(px(*x as f32 * scale))
                .top(px(*y as f32 * scale))
                .w(px((r - x) as f32 * scale))
                .h(px((d - y) as f32 * scale));
            area = area.child(if mode == Mode::After {
                overlay.bg(rgb(0))
            } else {
                overlay
                    .border_1()
                    .when(active, |s| s.border_2())
                    .border_color(rgb(if active { 0x368aff } else { 0xffb32c }))
                    .bg(rgba(0xffb32c26))
            });
        }
        if mode == Mode::Before
            && let Some((rect, _)) = regions.iter().find(|(_, id)| Some(*id) == selected)
        {
            for [x, y] in corners(*rect) {
                area = area.child(
                    div()
                        .absolute()
                        .left(px(x as f32 * scale - 3.5))
                        .top(px(y as f32 * scale - 3.5))
                        .size(px(7.))
                        .rounded(px(1.5))
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(0x1571da)),
                );
            }
        }
        // A mode change can arrive before GPUI paints the new overlays.
        let painted = self.painted.clone();
        let snapshot = (mode == Mode::After && !self.needs_detail()).then(|| PaintedMasks {
            zoom: pos.zoom,
            boxes: regions.iter().map(|(r, _)| *r).collect(),
        });
        area = area.child(
            canvas(
                move |b, _, _| measured.set(b),
                move |_, _, _, _| {
                    painted.replace(snapshot);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        let change = Rc::new(change);
        let select = change.clone();
        let finish = drag.clone();
        let area = area
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                if mode != Mode::Before {
                    return;
                }
                cx.stop_propagation();
                let gesture = Gesture::begin(point(e.position), scale, selected, &regions);
                if let Some(id) = gesture.id() {
                    select(Edit::Select(id), w, cx);
                }
                start.set(Some(gesture));
            })
            .on_mouse_up(MouseButton::Left, move |_, _, _| finish.set(None))
            .on_mouse_move(move |e: &MouseMoveEvent, w, cx| {
                if !e.dragging() || mode != Mode::Before {
                    drag.set(None);
                    return;
                }
                if let Some(gesture) = drag.get()
                    && let Some(rect) = gesture.bounds(draw(e.position), size)
                {
                    cx.stop_propagation();
                    let id = change(Edit::Set(gesture.id(), rect), w, cx);
                    if let Gesture::Draw(origin, _) = gesture {
                        drag.set(Some(Gesture::Draw(origin, id)));
                    }
                }
            });
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(viewport.measure())
            .child(
                div()
                    .id("region-scroll")
                    .debug_selector(|| "region-scroll".into())
                    .flex()
                    .size_full()
                    .overflow_scroll()
                    .track_scroll(&pos.scroll)
                    .when(width < vw, |el| el.justify_center())
                    .when(height < vh, |el| el.items_center())
                    .when(vw > 0. && vh > 0., |el| el.child(area)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redaction_reuses_fit_frame_but_releases_zoom_detail_on_navigation() {
        let fit = RegionPreview::new(image::RgbaImage::new(8, 8), [16, 16]);
        let mut view = Regions::new(&fit);
        assert!(Arc::ptr_eq(&view.image, &fit.frame));
        let full = Regions::frame(image::RgbaImage::new(16, 16));
        let weak = Arc::downgrade(&full);
        view.set_detail(full);
        drop(view);
        assert!(weak.upgrade().is_none());
        assert!(Arc::ptr_eq(&Regions::new(&fit).image, &fit.frame));
    }

    #[test]
    fn region_drag_is_in_source_pixels_at_all_zoom_levels() {
        for z in [1., 2., 4.] {
            let point = |x, y| location([x * z, y * z], [320. * z, 160. * z], [1280, 640]);
            let mut g = Gesture::Draw(point(80., 40.), None);
            let rect = g.bounds(point(120., 70.), [1280, 640]).unwrap();
            assert_eq!(rect, [320, 160, 480, 280]);
            g = Gesture::Move(point(80., 40.), (1, 0), rect);
            assert_eq!(
                g.bounds(point(400., -4.), [1280, 640]),
                Some([1120, 0, 1280, 120])
            );
        }
    }

    #[test]
    fn resize_each_corner_clamps_and_keeps_the_opposite_corner() {
        let id = (2, 1);
        let rect = [40, 50, 100, 140];
        for scale in [0.25, 1., 2., 4.] {
            for (i, p) in corners(rect).into_iter().enumerate() {
                let g = Gesture::begin(p, scale, Some(id), &[(rect, id)]);
                assert!(matches!(g, Gesture::Resize(..)));
                let fixed = corners(rect)[3 - i];
                for end in [[0, 0], [79, 84], [255, 255], fixed] {
                    let result = g.bounds(end, [240, 243]).unwrap();
                    assert_eq!(corners(result)[3 - i], fixed);
                    let [l, t, r, b] = result;
                    assert!(l < r && t < b && r <= 240 && b <= 243);
                }
            }
        }
    }
}
