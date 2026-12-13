use gpui::{
    App, CursorStyle, Div, FileDragPaths, FontWeight, Stateful, Window, div, prelude::*, rgb,
};

#[derive(Clone)]
pub struct Batch(std::rc::Rc<FileDragPaths>);

impl Batch {
    pub fn new(paths: impl IntoIterator<Item = (std::path::PathBuf, bool)>) -> Self {
        Self(std::rc::Rc::new(FileDragPaths::new(paths)))
    }

    fn available(&self, window: &mut Window, cx: &mut App) -> bool {
        if let Some((path, _)) = self.0.entries().iter().find(|(path, directory)| {
            !std::fs::metadata(path)
                .is_ok_and(|m| if *directory { m.is_dir() } else { m.is_file() })
        }) {
            super::warn(
                window,
                cx,
                "Item no longer available",
                &path.to_string_lossy(),
            );
            return false;
        }
        true
    }
}

struct DragPreview(usize);

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_full()
            .px_3()
            .py_1()
            .bg(rgb(0x246ce2))
            .text_color(rgb(0xffffff))
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .child(super::count_label(self.0))
    }
}

pub fn draggable(element: Stateful<Div>, batch: Batch) -> Stateful<Div> {
    let source = element
        .cursor(CursorStyle::OpenHand)
        .on_drag(batch, |batch, _, window, cx| {
            if cx.compositor_name() == "X11" {
                window.defer(cx, |window, cx| {
                    cx.stop_active_drag(window);
                    super::warn(
                        window,
                        cx,
                        "Drag out requires Wayland on Linux",
                        "This version of GPUI does not support dragging files out on X11.",
                    );
                });
            }
            #[cfg(windows)]
            {
                let paths = batch.clone();
                window.defer(cx, move |window, cx| {
                    cx.stop_active_drag(window);
                    if !paths.available(window, cx) {
                        return;
                    }
                    let files = paths
                        .0
                        .entries()
                        .iter()
                        .map(|(path, _)| path.clone())
                        .collect();
                    if let Err(err) = drag::start_drag(
                        window,
                        drag::DragItem::Files(files),
                        drag::Image::Raw(Vec::new()),
                        |_, _| {},
                        drag::Options::default(),
                    ) {
                        super::warn(window, cx, "Could not start drag", &err.to_string());
                    }
                });
            }
            cx.new(|_| DragPreview(batch.0.entries().len()))
        });
    #[cfg(windows)]
    {
        source
    }
    #[cfg(not(windows))]
    source.external_drag_payload(|batch: &Batch, window, cx| {
        batch
            .available(window, cx)
            .then(|| gpui::ExternalDragPayload::Files((*batch.0).clone()))
    })
}
