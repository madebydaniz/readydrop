use crate::{ShelfWindow, preview::preview};
use gpui::{
    App, CursorStyle, Div, FileDragPaths, Pixels, Point, Stateful, Window, div, prelude::*, px,
};

pub(crate) mod batch_rename;
mod conflict;
pub(crate) use conflict::available_name_avoiding;
mod destination;
mod dialog;
#[cfg(any(not(target_os = "macos"), test))]
mod portable;
pub(crate) mod recycling;
pub(crate) mod rename_panel;
pub(crate) mod trash;
pub use destination::Transfer;
pub(crate) use dialog::Dialog;

// A selected directory carries its descendants, regardless of shelf sort order.
fn top_level(sources: &[crate::shelf::Source]) -> impl Iterator<Item = &crate::shelf::Source> {
    let roots: std::collections::HashSet<_> = sources
        .iter()
        .filter(|s| s.directory && !s.path.is_symlink())
        .map(|s| s.path.as_path())
        .collect();
    sources
        .iter()
        .filter(move |s| !s.path.ancestors().skip(1).any(|p| roots.contains(p)))
}

pub(crate) use crate::platform::choose_folder;

#[derive(Clone)]
pub struct Batch(std::rc::Rc<Vec<crate::shelf::Source>>);

impl Batch {
    pub fn for_drag(shelf: &crate::shelf::Shelf) -> Self {
        let selection = shelf.has_selection();
        Self::new(
            shelf
                .items
                .iter()
                .filter(|i| if selection { i.selected } else { i.available() })
                .map(|i| i.source())
                .collect(),
        )
    }

    pub fn new(paths: Vec<crate::shelf::Source>) -> Self {
        Self(std::rc::Rc::new(paths))
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn contains(&self, path: &std::path::Path) -> bool {
        self.0.iter().any(|entry| entry.path == path)
    }

    fn resolve(&self) -> Result<FileDragPaths, &std::path::Path> {
        let paths = self
            .0
            .iter()
            .map(|item| {
                item.resolve()
                    .map(|p| (p, item.directory))
                    .ok_or(item.path.as_path())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(FileDragPaths::new(paths))
    }

    fn payload(&self, window: &mut Window, cx: &mut App) -> Option<FileDragPaths> {
        self.resolve()
            .map_err(|path| super::warn(window, cx, "missing", &path.to_string_lossy()))
            .ok()
    }
}

struct DragPreview {
    paths: Batch,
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
            .when_some(self.paths.0.last(), |el, item| {
                el.child(preview(&item.path, item.directory, item.content, side))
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
                #[cfg(any(windows, target_os = "linux"))]
                {
                    #[cfg(windows)]
                    let native = true;
                    #[cfg(target_os = "linux")]
                    let native = crate::platform::x11_drag(cx);
                    if native {
                        let paths = batch.clone();
                        window.defer(cx, move |window, cx| {
                            cx.stop_active_drag(window);
                            if let Some(files) = paths.payload(window, cx)
                                && let Err(error) =
                                    crate::platform::start_drag(&files, &paths.0, window, cx)
                            {
                                super::warn(window, cx, "drag-failed", &error.to_string());
                            }
                        });
                    }
                }
                #[cfg(target_os = "macos")]
                if batch.0.iter().any(|s| s.content.managed()) && !cx.is_test() {
                    let sources = batch.clone();
                    window.defer(cx, move |window, cx| {
                        if let Err(e) = crate::macos::start_drag(&sources.0, window) {
                            cx.stop_active_drag(window);
                            super::warn(window, cx, "drag-failed", &e.to_string());
                        }
                    });
                }
                let preview = cx.new(|_| DragPreview {
                    paths: batch.clone(),
                    offset,
                });
                // The platform retains the preview when it takes over the drag, even
                // while GPUI has no active drag inside the source window.
                if let Some(owner) = window.root::<ShelfWindow>().flatten() {
                    owner.update(cx, |shelf, cx| {
                        shelf.outgoing = Some(batch.clone());
                        shelf.drag_release = Some(cx.observe_release(&preview, |shelf, _, cx| {
                            shelf.outgoing = None;
                            cx.notify();
                        }));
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
        if crate::platform::x11_drag(cx) {
            return None;
        }
        #[cfg(target_os = "macos")]
        if batch.0.iter().any(|s| s.content.managed()) && !cx.is_test() {
            return None;
        }
        batch
            .payload(window, cx)
            .map(gpui::ExternalDragPayload::Files)
    })
}

#[test]
fn replacing_a_drag_source_between_scan_and_payload_never_transfers_the_replacement() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("A.txt");
    let b = dir.path().join("B.txt");
    fs::write(&a, "original").unwrap();
    let mut shelf = crate::Shelf::default();
    shelf.add(std::slice::from_ref(&a));
    shelf.apply_scan(shelf.scan()());
    let batch = Batch::new(shelf.batch());
    assert_eq!(batch.len(), 1);
    fs::rename(&a, &b).unwrap();
    fs::write(&a, "replacement").unwrap();
    #[cfg(target_os = "macos")]
    assert_eq!(
        fs::read_to_string(&batch.resolve().unwrap().entries()[0].0).unwrap(),
        "original"
    );
    #[cfg(not(target_os = "macos"))]
    assert!(batch.resolve().is_err());
    fs::remove_file(b).unwrap();
    assert!(batch.resolve().is_err());
}
