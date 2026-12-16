use crate::{ShelfWindow, warn};
use gpui::{Context, Window, prelude::*};
use std::path::PathBuf;

pub fn show(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<ShelfWindow>) {
    if paths.is_empty() {
        return;
    }
    let task = cx.background_spawn(async move { crate::platform::properties(&paths) });
    cx.spawn_in(window, async move |this, cx| {
        if let Err(message) = task.await {
            let _ = this.update_in(cx, |_, w, cx| warn(w, cx, "info-failed", &message));
        }
    })
    .detach();
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use std::fs;

    #[gpui::test]
    fn properties_use_all_available_objects_even_when_one_is_selected(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("A & B #1.txt");
        fs::write(&file, "test").unwrap();
        let folder = dir.path().join("Test folder");
        fs::create_dir(&folder).unwrap();
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        owner.update(w, |view, _| {
            view.shelf
                .add(&[file.clone(), folder.clone(), dir.path().join("missing")]);
            view.shelf.apply_scan(view.shelf.scan()());
            view.shelf.items[0].selected = true;
            assert_eq!(view.available_paths(), [file, folder]);
            assert_eq!(view.shelf.batch().len(), 1);
        });
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn native_requests_continue_after_one_failure() {
        let paths = ["first", "second"].map(PathBuf::from);
        let mut calls = Vec::new();
        let error = crate::platform::each_property_request(&paths, |path| {
            calls.push(path.to_owned());
            path == paths[1]
        });
        assert_eq!(calls, paths);
        assert_eq!(error, Err("first".into()));
    }
}
