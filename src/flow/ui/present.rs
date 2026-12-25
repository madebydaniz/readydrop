use super::*;
use crate::{identity::Identity, shelf::Availability};
use std::collections::HashMap;

pub(in crate::flow) struct Publication {
    pub source: Option<(PathBuf, Identity)>,
    pub path: PathBuf,
    pub bytes: u64,
}
#[derive(Default)]
pub(in crate::flow) struct Results {
    pub files: Vec<Publication>,
    pub prior: Vec<PathBuf>,
    pub new_shelf: Option<Uuid>,
    pub in_place: bool,
}

impl Results {
    fn replace(&self, view: &mut ShelfWindow) -> bool {
        let changes: HashMap<_, _> = self
            .files
            .iter()
            .filter_map(|file| {
                let (path, id) = file.source.as_ref()?;
                Some((path, (id, file)))
            })
            .collect();
        let mut changed = false;
        for item in &mut view.shelf.items {
            let Some(&(id, file)) = changes.get(&item.path) else {
                continue;
            };
            if item.reference.identity().is_some_and(|old| &old != id) {
                continue;
            }
            item.path = file.path.clone();
            item.content = Default::default();
            item.reference = Default::default();
            item.reference.remember(&item.path);
            item.availability = Availability::Available;
            item.bytes = Some(file.bytes);
            changed = true;
        }
        changed
    }

    pub(in crate::flow) fn publish(
        self,
        show: Show,
        view: &mut ShelfWindow,
        w: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        if self.files.is_empty() {
            return;
        }
        let paths: Vec<_> = self.files.iter().map(|f| f.path.clone()).collect();
        for path in &paths {
            gpui::ImageSource::from(path.clone()).remove_asset(cx);
        }
        if show == Show::Current || self.in_place {
            let changed = self.replace(view);
            if show == Show::Current {
                view.collect_results(&paths, &self.selection(), w, cx);
            } else if changed {
                refresh(view, w, cx);
            }
        }
        match show {
            Show::New => {
                let selected = self.selection();
                let id = self.new_shelf.unwrap_or_else(Uuid::new_v4);
                let retry = self.new_shelf.is_some();
                cx.defer(move |cx| {
                    if retry
                        && with_shelf(id, cx, |v, w, cx| {
                            v.collect_results(&paths, &selected, w, cx)
                        })
                    {
                        return;
                    }
                    crate::app::open_results(cx, id, paths)
                });
            }
            Show::Manager => ShelfWindow::show_files(paths, cx),
            Show::Current => (),
        }
        if self.in_place {
            self.refresh_others(w, cx)
        }
    }

    fn selection(&self) -> Vec<PathBuf> {
        self.prior
            .iter()
            .cloned()
            .chain(self.files.iter().map(|f| f.path.clone()))
            .collect()
    }
    fn refresh_others(self, w: &Window, cx: &mut Context<ShelfWindow>) {
        let owner = w.window_handle().window_id();
        cx.defer(move |cx| {
            for other in cx
                .windows()
                .into_iter()
                .filter(|h| h.window_id() != owner)
                .filter_map(|h| h.downcast::<ShelfWindow>())
            {
                let _ = other.update(cx, |v, w, cx| {
                    if self.replace(v) {
                        refresh(v, w, cx)
                    }
                });
            }
        });
    }
}
fn refresh(view: &mut ShelfWindow, w: &mut Window, cx: &mut Context<ShelfWindow>) {
    view.shelf.sort_by(view.shelf.sort);
    view.watch_files(w, cx);
    view.refresh_title(w, cx);
    cx.notify();
}
pub(in crate::flow) fn with_shelf(
    id: Uuid,
    cx: &mut App,
    apply: impl FnOnce(&mut ShelfWindow, &mut Window, &mut Context<ShelfWindow>),
) -> bool {
    for handle in cx
        .windows()
        .into_iter()
        .filter_map(|h| h.downcast::<ShelfWindow>())
    {
        if handle.read(cx).is_ok_and(|v| v.history_id == id) {
            return handle.update(cx, apply).is_ok();
        }
    }
    false
}
impl Panel {
    pub(super) fn present(
        &self,
        files: &[job::Published],
        view: &mut ShelfWindow,
        w: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        let files = files
            .iter()
            .map(|f| {
                let source = self
                    .plan
                    .files
                    .iter()
                    .find(|i| Some(i.key) == f.replace)
                    .and_then(|i| Some((i.path.clone(), i.info.as_ref().ok()?.0.identity.clone())));
                Publication {
                    source,
                    path: f.path.clone(),
                    bytes: f.after,
                }
            })
            .collect();
        Results {
            files,
            in_place: self.in_place(),
            ..Default::default()
        }
        .publish(
            if self.is_quick() {
                self.show
            } else {
                Show::Current
            },
            view,
            w,
            cx,
        );
    }
}
