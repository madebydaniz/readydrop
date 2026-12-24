use gpui::{
    App, Bounds, ImageSource, MouseButton, MouseMoveEvent, Pixels, RenderImage, canvas, div, img,
    prelude::*, px, rgb, rgba,
};
use std::{cell::Cell, rc::Rc, sync::Arc};

type Rect = [u32; 4];
type Point = [u32; 2];

#[derive(Clone, Copy)]
struct Gesture {
    start: Point,
    created: Option<usize>,
    moving: Option<(usize, Rect)>,
}

fn location(position: [f32; 2], extent: [f32; 2], size: Point) -> Point {
    std::array::from_fn(|i| {
        ((position[i] / extent[i]).clamp(0., 1.) * size[i] as f32).round() as u32
    })
}
impl Gesture {
    fn bounds(&self, end: Point, size: Point) -> Option<Rect> {
        let [x, y] = self.start;
        let [a, b] = end;
        if let Some((_, [l, t, r, d])) = self.moving {
            let u = l
                .saturating_add_signed(a as i32 - x as i32)
                .min(size[0] - (r - l));
            let v = t
                .saturating_add_signed(b as i32 - y as i32)
                .min(size[1] - (d - t));
            Some([u, v, u + r - l, v + d - t])
        } else if x != a && y != b {
            Some([x.min(a), y.min(b), x.max(a), y.max(b)])
        } else {
            None
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Position {
    pub zoom: u32,
    scroll: gpui::ScrollHandle,
    viewport: Rc<Cell<[f32; 2]>>,
    reveal: Cell<Option<Rect>>,
}
impl Position {
    pub fn reveal(&self, r: Rect) {
        self.reveal.set(Some(r))
    }
}
pub(crate) struct Regions {
    image: Arc<RenderImage>,
    full_resolution: bool,
    size: Point,
    drag: Rc<Cell<Option<Gesture>>>,
    pub position: Position,
}
impl Regions {
    pub fn frame(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
        for p in pixels.pixels_mut() {
            p.0.swap(0, 2)
        }
        Arc::new(RenderImage::new([image::Frame::new(pixels)]))
    }

    pub fn new(preview: &image::RgbaImage, size: Point) -> Self {
        Self {
            image: Self::frame(preview.clone()),
            full_resolution: preview.dimensions() == (size[0], size[1]),
            size,
            drag: Rc::default(),
            position: Position::default(),
        }
    }
    pub fn needs_detail(&self) -> bool {
        !self.full_resolution && self.position.zoom > 0
    }

    pub fn set_detail(&mut self, frame: Arc<RenderImage>) {
        self.image = frame;
        self.full_resolution = true;
    }

    pub fn view<F: Fn(Option<usize>, Rect, &mut App) -> Option<usize> + 'static>(
        &self,
        regions: Vec<(Rect, Option<usize>)>,
        after: bool,
        selected: Option<Rect>,
        owner: gpui::EntityId,
        change: F,
    ) -> impl IntoElement + use<F> {
        let size = self.size;
        let pos = &self.position;
        let [vw, vh] = pos.viewport.get();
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
        let mut area = div()
            .id("region-editor")
            .debug_selector(|| "region-editor".into())
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .bg(rgb(0x696b70))
            .child(img(ImageSource::Render(self.image.clone())).size_full())
            .child(
                canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );
        for ([x, y, r, d], index) in &regions {
            let active = selected == Some([*x, *y, *r, *d]);
            let overlay = div()
                .absolute()
                .left(px(*x as f32 * scale))
                .top(px(*y as f32 * scale))
                .w(px((r - x) as f32 * scale))
                .h(px((d - y) as f32 * scale));
            area = area.child(if after {
                overlay.bg(rgb(0))
            } else {
                overlay
                    .border_1()
                    .when(active, |s| s.border_2())
                    .border_color(rgb(if active {
                        0x368aff
                    } else if index.is_some() {
                        0x30dcff
                    } else {
                        0xffb32c
                    }))
                    .bg(rgba(0xffb32c26))
            });
        }
        if !after && let Some([x, y, r, d]) = selected {
            area = area.child(
                div()
                    .absolute()
                    .left(px(x as f32 * scale))
                    .top(px(y as f32 * scale))
                    .w(px((r - x) as f32 * scale))
                    .h(px((d - y) as f32 * scale))
                    .border_2()
                    .border_color(rgb(0x368aff)),
            );
        }
        let area = area
            .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                cx.stop_propagation();
                let [x, y] = point(e.position);
                let moving = regions.iter().rev().find_map(|&([l, t, r, b], i)| {
                    i.filter(|_| x >= l && x < r && y >= t && y < b)
                        .map(|id| (id, [l, t, r, b]))
                });
                start.set((!after).then_some(Gesture {
                    start: [x, y],
                    moving,
                    created: None,
                }));
            })
            .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                if !e.dragging() || after {
                    drag.set(None);
                    return;
                }
                if let Some(mut gesture) = drag.get()
                    && let Some(rect) = gesture.bounds(draw(e.position), size)
                {
                    cx.stop_propagation();
                    let index = change(gesture.moving.map(|v| v.0).or(gesture.created), rect, cx);
                    if gesture.moving.is_none()
                        && let Some(id) = index
                    {
                        // While drawing, keep both endpoints free and update the same region.
                        gesture.created = Some(id);
                        drag.set(Some(gesture));
                    }
                }
            });
        let viewport = pos.viewport.clone();
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                canvas(
                    move |b, _, cx| {
                        let s = [b.size.width.as_f32(), b.size.height.as_f32()];
                        if viewport.replace(s) != s {
                            cx.notify(owner);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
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
                    .child(area),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn region_drag_is_in_source_pixels_at_all_zoom_levels() {
        for z in [1., 2., 4.] {
            let point = |x, y| location([x * z, y * z], [320. * z, 160. * z], [1280, 640]);
            let mut g = Gesture {
                start: point(80., 40.),
                moving: None,
                created: None,
            };
            let rect = g.bounds(point(120., 70.), [1280, 640]).unwrap();
            assert_eq!(rect, [320, 160, 480, 280]);
            g.moving = Some((1, rect));
            assert_eq!(
                g.bounds(point(400., -4.), [1280, 640]),
                Some([1120, 0, 1280, 120])
            );
        }
    }
}
