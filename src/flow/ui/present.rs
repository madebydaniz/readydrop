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
    pub prior: Vec<(PathBuf, Option<Identity>)>,
    pub new_shelf: Option<Uuid>,
    pub in_place: bool,
}

impl Results {
    pub(in crate::flow) fn withdraw(
        show: Show,
        id: Option<Uuid>,
        paths: Vec<PathBuf>,
        view: &mut ShelfWindow,
        cx: &mut Context<ShelfWindow>,
    ) {
        Self::reconcile(show, id, paths, vec![], view, cx);
    }

    fn reconcile(
        show: Show,
        id: Option<Uuid>,
        removed: Vec<PathBuf>,
        verified: Vec<(PathBuf, Option<Identity>)>,
        view: &mut ShelfWindow,
        cx: &mut Context<ShelfWindow>,
    ) {
        if removed.is_empty() && verified.is_empty() {
            return;
        }
        let update = move |v: &mut ShelfWindow, cx: &mut Context<ShelfWindow>| {
            for item in &mut v.shelf.items {
                if removed.contains(&item.path) {
                    item.selected = false;
                    item.withdrawn = true;
                } else if item.withdrawn
                    && let Some((_, Some(id))) =
                        verified.iter().find(|(path, _)| path == &item.path)
                    && item.reference.identity().as_ref() == Some(id)
                    && let Ok(meta) = item.source().checked_metadata()
                    && meta.is_file()
                {
                    // Retry already verified the content. Recheck the live reference
                    // after dispatch without changing the user's selection.
                    item.withdrawn = false;
                    item.bytes = Some(meta.len());
                    item.availability = Availability::Available;
                }
            }
            cx.notify();
        };
        match (show, id) {
            (Show::Current, _) => update(view, cx),
            (Show::New, Some(id)) => cx.defer(move |cx| {
                with_shelf(id, cx, |v, _, cx| update(v, cx));
            }),
            _ => {}
        }
    }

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
            item.withdrawn = false;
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
        self.publish_after(None, show, view, w, cx);
    }

    pub(in crate::flow) fn publish_after(
        self,
        previous: Option<Vec<PathBuf>>,
        show: Show,
        view: &mut ShelfWindow,
        w: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        let retry = previous.is_some();
        if let Some(mut paths) = previous {
            paths.retain(|p| !self.prior.iter().any(|(path, _)| path == p));
            Self::reconcile(show, self.new_shelf, paths, self.prior.clone(), view, cx);
        }
        if self.files.is_empty() {
            return;
        }
        let paths: Vec<_> = self.files.iter().map(|f| f.path.clone()).collect();
        for path in &paths {
            gpui::ImageSource::from(path.clone()).remove_asset(cx);
        }
        let selected = self.selection();
        let collect = move |v: &mut ShelfWindow,
                            w: &mut Window,
                            cx: &mut Context<ShelfWindow>,
                            paths: &[PathBuf],
                            mut selected: Vec<PathBuf>| {
            if retry && v.shelf.has_selection() && v.shelf.selection_count() == 0 {
                selected.clear();
            } else if retry {
                selected
                    .retain(|path| !v.shelf.items.iter().any(|i| i.withdrawn && i.path == *path));
                selected.extend(
                    v.shelf
                        .items
                        .iter()
                        .filter(|i| i.selected)
                        .map(|i| i.path.clone()),
                );
            }
            v.collect_results(paths, &selected, w, cx);
        };
        if show == Show::Current || self.in_place {
            let changed = self.replace(view);
            if show == Show::Current {
                collect(view, w, cx, &paths, selected.clone());
            } else if changed {
                refresh(view, w, cx);
            }
        }
        match show {
            Show::New => {
                let id = self.new_shelf.unwrap_or_else(Uuid::new_v4);
                let reuse = self.new_shelf.is_some();
                cx.defer(move |cx| {
                    if reuse
                        && with_shelf(id, cx, |v, w, cx| {
                            collect(v, w, cx, &paths, selected.clone())
                        })
                    {
                        return;
                    }
                    crate::app::open_results(cx, id, selected)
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
            .map(|(path, _)| path.clone())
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
        retry: bool,
        view: &mut ShelfWindow,
        w: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        let mut results = Results {
            in_place: self.in_place(),
            new_shelf: self.is_quick().then_some(self.result_id),
            ..Default::default()
        };
        let previous = retry.then(|| self.report.files.iter().map(|f| f.path.clone()).collect());
        results.files = files
            .iter()
            .filter_map(|f| {
                if retry
                    && self
                        .report
                        .files
                        .iter()
                        .any(|old| old.key == f.key && old.path == f.path && old.stamp == f.stamp)
                {
                    results
                        .prior
                        .push((f.path.clone(), Some(f.stamp.identity.clone())));
                    return None;
                }
                let source = self
                    .plan
                    .files
                    .iter()
                    .find(|i| Some(i.key) == f.replace)
                    .and_then(|i| Some((i.path.clone(), i.info.as_ref().ok()?.0.identity.clone())));
                Some(Publication {
                    source,
                    path: f.path.clone(),
                    bytes: f.after,
                })
            })
            .collect();
        results.publish_after(
            previous,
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
