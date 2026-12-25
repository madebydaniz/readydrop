use gpui::{
    App, Bounds, Div, MouseButton, MouseMoveEvent, ObjectFit, Pixels, Window, canvas, div, img,
    prelude::*, px, rgb, rgba,
};
use std::{cell::Cell, path::Path, rc::Rc};

pub(crate) fn picture(path: &Path, w: f32, h: f32) -> Div {
    div()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .relative()
        .bg(rgb(0x151515))
        .rounded(px(7.))
        .overflow_hidden()
        .child(
            img(path.to_owned())
                .size_full()
                .object_fit(ObjectFit::Contain),
        )
}

pub(crate) fn crop_area(
    path: &Path,
    dims: (u32, u32),
    rect: (u32, u32, u32, u32),
    change: impl Fn(&(u8, u8), &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (w, h) = (dims.0 as f32, dims.1 as f32);
    let scale = (350. / w).min(188. / h);
    let (cw, ch, left, top) = rect;
    let (a, b) = (cw as f32, ch as f32);
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let measured = bounds.clone();
    let move_to = Rc::new(
        move |pos: gpui::Point<Pixels>, win: &mut Window, cx: &mut App| {
            let bounds = bounds.get();
            let axis = |t: f32, d: f32, c: f32| {
                if d <= c {
                    50
                } else {
                    (((t / scale - c * 0.5) / (d - c)).clamp(0., 1.) * 100.).round() as u8
                }
            };
            change(
                &(
                    axis(f32::from(pos.x - bounds.left()), w, a),
                    axis(f32::from(pos.y - bounds.top()), h, b),
                ),
                win,
                cx,
            );
        },
    );
    let drag = move_to.clone();
    picture(path, w * scale, h * scale)
        .id("crop-area")
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
            cx.stop_propagation();
            move_to(e.position, w, cx)
        })
        .on_mouse_move(move |e: &MouseMoveEvent, w, cx| {
            if e.dragging() {
                cx.stop_propagation();
                drag(e.position, w, cx)
            }
        })
        .child(
            canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(px(left as f32 * scale))
                .top(px(top as f32 * scale))
                .w(px(a * scale))
                .h(px(b * scale))
                .border_2()
                .border_color(rgb(0xffffff))
                .bg(rgba(0xffffff18)),
        )
}
