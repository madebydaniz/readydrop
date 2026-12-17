use super::*;
use crate::{identity::Identity, shelf::Availability};
use std::collections::HashMap;

struct Change {
    original: Identity,
    path: PathBuf,
    bytes: u64,
}

fn refresh(
    view: &mut ShelfWindow,
    changes: &HashMap<PathBuf, Change>,
    select: bool,
    w: &mut Window,
    cx: &mut Context<ShelfWindow>,
) {
    let mut changed = false;
    for item in &mut view.shelf.items {
        let Some(change) = changes.get(&item.path) else {
            if select {
                item.selected = false
            }
            continue;
        };
        if item
            .reference
            .identity()
            .is_some_and(|id| id != change.original)
        {
            continue;
        }
        item.path = change.path.clone();
        item.reference = Default::default();
        item.reference.remember(&item.path);
        item.availability = Availability::Available;
        item.bytes = Some(change.bytes);
        item.selected |= select;
        changed = true;
    }
    if changed {
        view.shelf.sort_by(view.shelf.sort);
        view.watch_files(w, cx);
        view.refresh_title(w, cx);
        cx.notify();
    }
}

impl Panel {
    pub(super) fn present(
        &self,
        files: &[job::Published],
        view: &mut ShelfWindow,
        w: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        if files.is_empty() {
            return;
        }
        let mut changes = HashMap::new();
        let mut paths = Vec::new();
        for f in files {
            gpui::ImageSource::from(f.path.clone()).remove_asset(cx);
            paths.push(f.path.clone());
            let Some(source) = self.plan.files.iter().find(|i| Some(i.key) == f.replace) else {
                continue;
            };
            let Ok((old, _)) = &source.info else { continue };
            changes.insert(
                source.path.clone(),
                Change {
                    original: old.identity.clone(),
                    path: f.path.clone(),
                    bytes: f.after,
                },
            );
        }
        let current = self.show == Show::Current;
        if current && self.step().tool.document() {
            view.collect(&paths, w, cx);
            for item in &mut view.shelf.items {
                item.selected = paths.contains(&item.path);
            }
        } else if current || self.in_place() {
            refresh(view, &changes, current, w, cx);
        }
        if self.in_place() {
            let owner = w.window_handle().window_id();
            cx.defer(move |cx| {
                for other in cx
                    .windows()
                    .into_iter()
                    .filter(|h| h.window_id() != owner)
                    .filter_map(|h| h.downcast::<ShelfWindow>())
                {
                    let _ = other.update(cx, |v, w, cx| refresh(v, &changes, false, w, cx));
                }
            });
        }
        match self.show {
            Show::New => ShelfWindow::show_new(paths, cx),
            Show::Manager => ShelfWindow::show_files(paths, cx),
            Show::Current => (),
        }
    }
}
