use crate::{ShelfWindow, preview::preview};
use gpui::{
    App, CursorStyle, Div, FileDragPaths, PathPromptOptions, Pixels, Point, Stateful, Window, div,
    prelude::*, px,
};
use std::path::PathBuf;

pub(crate) mod batch_rename;
mod conflict;
mod destination;
mod dialog;
#[cfg(any(not(target_os = "macos"), test))]
mod portable;
pub(crate) mod recycling;
mod rename;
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

pub fn choose_folder(
    _window: &Window,
    cx: &App,
    prompt: &str,
) -> gpui::Task<Result<Option<PathBuf>, String>> {
    let title = crate::i18n::tr(prompt);
    #[cfg(target_os = "macos")]
    if let Some(parent) = crate::macos::view(_window).and_then(|view| view.window()) {
        return cx
            .foreground_executor()
            .spawn(crate::macos::transfer::choose_folder(parent, title));
    }

    let response = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(title.into()),
    });
    cx.foreground_executor().spawn(async move {
        match response.await {
            Ok(Ok(paths)) => Ok(paths.and_then(|mut paths| paths.pop())),
            _ => Err(crate::i18n::tr("folder-picker-failed")),
        }
    })
}

#[derive(Clone)]
pub struct Batch(std::rc::Rc<Vec<crate::shelf::Source>>);

impl Batch {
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
                el.child(preview(&item.path, item.directory, side))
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
                        if let Some(paths) = paths.payload(window, cx)
                            && let Err(error) = crate::linux::start_drag(&paths, window, cx)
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
                        let Some(paths) = paths.payload(window, cx) else {
                            return;
                        };
                        let files = paths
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
                    paths: batch.clone(),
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
