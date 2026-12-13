use crate::{ShelfWindow, preview::preview};
use gpui::{
    App, CursorStyle, Div, FileDragPaths, Pixels, Point, Stateful, Window, div, prelude::*, px,
};

#[derive(Clone)]
pub struct Batch(std::rc::Rc<FileDragPaths>);

impl Batch {
    pub fn new(paths: impl IntoIterator<Item = (std::path::PathBuf, bool)>) -> Self {
        Self(std::rc::Rc::new(FileDragPaths::new(paths)))
    }

    pub fn len(&self) -> usize {
        self.0.entries().len()
    }

    pub fn contains(&self, path: &std::path::Path) -> bool {
        self.0.entries().iter().any(|(entry, _)| entry == path)
    }

    fn available(&self, window: &mut Window, cx: &mut App) -> bool {
        if let Some((path, _)) = self.0.entries().iter().find(|(path, directory)| {
            !std::fs::metadata(path)
                .is_ok_and(|m| if *directory { m.is_dir() } else { m.is_file() })
        }) {
            super::warn(window, cx, "missing", &path.to_string_lossy());
            return false;
        }
        true
    }
}

struct DragPreview {
    paths: std::rc::Rc<FileDragPaths>,
    offset: Point<Pixels>,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let side = 72.;
        div()
            .relative()
            .left(self.offset.x - px(side / 2.))
            .top(self.offset.y - px(side / 2.))
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .when_some(self.paths.entries().last(), |el, (path, directory)| {
                el.child(preview(path, *directory, side))
            })
    }
}

pub fn draggable(element: Stateful<Div>, batch: Batch) -> Stateful<Div> {
    if batch.len() == 0 {
        return element;
    }
    let source =
        element
            .cursor(CursorStyle::OpenHand)
            .on_drag(batch, |batch, offset, window, cx| {
                #[cfg(target_os = "linux")]
                if cx.compositor_name() == "X11" {
                    let paths = batch.clone();
                    window.defer(cx, move |window, cx| {
                        cx.stop_active_drag(window);
                        if paths.available(window, cx)
                            && let Err(error) = crate::linux::start_drag(&paths.0, window, cx)
                        {
                            super::warn(window, cx, "drag-failed", &error.to_string());
                        }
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
                            super::warn(window, cx, "drag-failed", &err.to_string());
                        }
                    });
                }
                let preview = cx.new(|_| DragPreview {
                    paths: batch.0.clone(),
                    offset,
                });
                // The platform retains the preview when it takes over the drag, even
                // while GPUI has no active drag inside the source window.
                if let Some(owner) = window.root::<ShelfWindow>().flatten() {
                    owner.update(cx, |shelf, cx| {
                        shelf.outgoing = Some(batch.clone());
                        cx.observe_release(&preview, |shelf, _, cx| {
                            shelf.outgoing = None;
                            cx.notify();
                        })
                        .detach();
                        cx.notify();
                    });
                }
                preview
            });
    #[cfg(windows)]
    {
        source
    }
    #[cfg(not(windows))]
    source.external_drag_payload(|batch: &Batch, window, cx| {
        #[cfg(target_os = "linux")]
        if cx.compositor_name() == "X11" {
            return None;
        }
        batch
            .available(window, cx)
            .then(|| gpui::ExternalDragPayload::Files((*batch.0).clone()))
    })
}
