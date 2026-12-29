use crate::{
    ShelfWindow,
    app::{open_window, recovery},
    macos::{self, activation::alert},
    platform::clipboard,
    settings::activation::{Activation, Destination},
};
use gpui::App;
pub fn paste(cx: &mut App) {
    let task = clipboard::read(cx);
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| match result {
            Ok(Some(files)) => deliver(files, cx),
            Ok(None) => crate::ui::components::prompt::inform(cx, "clipboard-empty", "copy-first"),
            Err(error) => alert(cx, "add-failed", error.to_string()),
        });
    })
    .detach();
}

fn deliver(files: gpui::ExternalPaths, cx: &mut App) {
    match cx.global::<Activation>().clipboard {
        Destination::Visible => {
            let mut windows = cx.window_stack().unwrap_or_default();
            windows.extend(cx.windows());
            for handle in windows
                .into_iter()
                .filter_map(|w| w.downcast::<ShelfWindow>())
            {
                let added = handle.update(cx, |shelf, window, cx| {
                    let visible = macos::visible(window);
                    if visible {
                        shelf.collect(files.paths(), window, cx);
                    }
                    visible
                });
                if added.unwrap_or(false) {
                    return;
                }
            }
        }
        Destination::LastClosed => {
            if let Some(saved) = recovery::entries(cx).first() {
                recovery::present(saved.clone(), Some(files), cx);
                return;
            }
        }
        Destination::New => {}
    }
    open_window(cx, None, Some(files), false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, TestAppContext};
    #[gpui::test]
    fn repeat_paste_into_last_closed_shelf_keeps_history_identity(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["first", "second"].map(|name| dir.path().join(name));
        for path in &paths {
            std::fs::write(path, "unchanged").unwrap();
        }
        cx.update(|cx| {
            recovery::install(cx, dir.path().join("history.json"));
            cx.set_global(Activation {
                clipboard: Destination::LastClosed,
                ..Activation::default()
            });
        });
        let (shelf, panel) = cx.add_window_view(ShelfWindow::new);
        panel.update(|window, cx| {
            shelf.update(cx, |v, cx| v.collect(&paths[..1], window, cx));
        });
        drop(shelf);
        panel.update(|window, _| window.remove_window());
        cx.run_until_parked();
        let id = cx.update(|cx| {
            let id = recovery::entries(cx)[0].id;
            cx.write_to_clipboard(ClipboardItem {
                entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                    [paths[1].clone()].into_iter().collect(),
                ))],
            });
            paste(cx);
            id
        });
        cx.run_until_parked();
        cx.update(paste);
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            let handle = cx.windows()[0].downcast::<ShelfWindow>().unwrap();
            handle
                .update(cx, |shelf, window, _| {
                    assert_eq!(shelf.history_id, id);
                    assert!(
                        shelf
                            .shelf
                            .in_added_order()
                            .into_iter()
                            .map(|i| &i.path)
                            .eq(&paths)
                    );
                    window.remove_window();
                })
                .unwrap();
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(recovery::entries(cx).len(), 1);
            assert_eq!(recovery::entries(cx)[0].id, id);
            assert_eq!(recovery::entries(cx)[0].paths, paths);
        });
    }

    #[gpui::test]
    fn clipboard_reuses_the_visible_shelf_and_falls_back_to_new(cx: &mut TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        cx.update(|cx| {
            cx.set_global(Activation {
                clipboard: Destination::Visible,
                ..Activation::default()
            });
            let paths = ExternalPaths([file.path().to_owned()].into_iter().collect());
            cx.write_to_clipboard(ClipboardItem {
                entries: vec![ClipboardEntry::ExternalPaths(paths)],
            });
            paste(cx);
        });
        cx.run_until_parked();
        cx.update(paste);
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            let handle = cx.windows()[0].downcast::<ShelfWindow>().unwrap();
            assert_eq!(handle.read(cx).unwrap().shelf.items.len(), 1);
            cx.global_mut::<Activation>().clipboard = Destination::New;
            paste(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(cx.windows().len(), 2));
    }
}
