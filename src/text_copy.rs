use crate::{
    ShelfWindow,
    identity::Identity,
    shelf::{Item, Shelf, Source},
};
use encoding_rs::{DecoderResult, UTF_8};
use gpui::{ClipboardItem, Context, Window, prelude::*};
use std::{fs::File, io::Read};

pub fn copy(shelf: &Shelf, window: &mut Window, cx: &mut Context<ShelfWindow>) {
    let sources: Vec<_> = shelf.available_files().map(Item::source).collect();
    let task = cx.background_spawn(async move { combined(&sources) });
    cx.spawn_in(window, async move |this, cx| {
        let text = task.await;
        let _ = this.update_in(cx, |_, _, cx| {
            if text.is_empty() {
                crate::ui::components::prompt::inform(cx, "menu-text", "menu-text-empty");
            } else {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        });
    })
    .detach();
}

fn combined(sources: &[Source]) -> String {
    let mut files = sources.iter().filter_map(read_text);
    let Some(mut output) = files.next() else {
        return String::new();
    };
    for text in files {
        // Only normalize the join. Keep indentation and internal blank lines intact.
        output.truncate(output.trim_end_matches(['\r', '\n']).len());
        output.push_str("\n\n");
        output.push_str(text.trim_start_matches(['\r', '\n']));
    }
    output
}

fn read_text(source: &Source) -> Option<String> {
    if !source.checked_metadata().ok()?.is_file() {
        return None;
    }
    let mut file = File::open(&source.path).ok()?;
    if Identity::of(&file).ok()? != source.reference.identity()? {
        return None;
    }

    // Decode UTF-8 or BOM-marked UTF-16 incrementally so a binary file can be skipped early.
    let mut decoder = UTF_8.new_decoder();
    let mut buf = [0; 8192];
    let mut text = String::new();
    loop {
        let n = file.read(&mut buf).ok()?;
        let start = text.len();
        text.try_reserve(decoder.max_utf8_buffer_length_without_replacement(n)?)
            .ok()?;
        let (status, _) =
            decoder.decode_to_string_without_replacement(&buf[..n], &mut text, n == 0);
        if !matches!(status, DecoderResult::InputEmpty)
            || text[start..]
                .chars()
                .any(|c| c.is_control() && !c.is_whitespace())
        {
            return None;
        }
        if n == 0 {
            return (!text.trim_matches(['\r', '\n']).is_empty()).then_some(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ShelfAction, shelf::Sort};
    use std::{fs, path::PathBuf};

    fn copy_from_shelf(
        cx: &mut gpui::TestAppContext,
        paths: &[PathBuf],
        select: Option<usize>,
    ) -> String {
        let (view, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string("unchanged".into()));
            view.update(cx, |view, cx| {
                view.shelf.add(paths);
                view.shelf.apply_scan(view.shelf.scan()());
                view.shelf.sort_by(Sort::Name);
                if let Some(index) = select {
                    view.shelf.items[index].selected = true;
                }
                view.perform(ShelfAction::CopyText, window, cx);
            });
        });
        w.run_until_parked();
        w.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    }

    #[gpui::test]
    fn one_paste_in_shelf_order_ignores_binary_empty_and_folders(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["z.txt", "a", "b.txt", "c.txt", "d.md", "folder"].map(|p| dir.path().join(p));
        fs::write(&paths[0], "\n  last line").unwrap();
        fs::write(&paths[1], "\u{feff}Grüße\n\n  indented\r\n\r\n").unwrap();
        fs::write(&paths[2], b"binary\0data").unwrap();
        fs::write(&paths[3], "").unwrap();
        let utf16: Vec<_> = "\u{feff}سلام"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        fs::write(&paths[4], utf16).unwrap();
        fs::create_dir(&paths[5]).unwrap();
        fs::write(paths[5].join("nested.txt"), "not on the shelf").unwrap();
        assert_eq!(
            copy_from_shelf(cx, &paths, None),
            "Grüße\n\n  indented\n\nسلام\n\n  last line"
        );
    }

    #[gpui::test]
    fn copy_text_only_reads_the_selection(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["first", "second"].map(|file| dir.path().join(file));
        fs::write(&paths[0], "Unselected").unwrap();
        fs::write(&paths[1], "Selected").unwrap();
        assert_eq!(copy_from_shelf(cx, &paths, Some(1)), "Selected");
    }

    #[gpui::test]
    fn no_text_leaves_clipboard_intact(cx: &mut gpui::TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(
            copy_from_shelf(cx, &[file.path().to_owned()], None),
            "unchanged"
        );
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn both_shelf_menus_copy_plain_text_in_one_click(cx: &mut gpui::TestAppContext) {
        use gpui::{ScrollDelta, ScrollEvent, point, px};
        let dir = tempfile::tempdir().unwrap();
        let paths = ["first", "second"].map(|name| dir.path().join(name));
        fs::write(&paths[0], "One\n").unwrap();
        fs::write(&paths[1], "Two").unwrap();
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        for expanded in [false, true] {
            w.simulate_resize(crate::panel_size(expanded));
            owner.update(w, |view, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
                view.shelf.add(&paths);
                view.shelf.apply_scan(view.shelf.scan()());
                view.expanded = expanded;
                view.popup = Some((crate::shelf::window::ShelfMenu::Actions, Default::default()));
                cx.notify();
            });
            w.run_until_parked();
            w.simulate_event(ScrollEvent {
                position: point(px(160.), px(100.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-80.))),
                ..Default::default()
            });
            w.run_until_parked();
            let button = w.debug_bounds("menu-text").unwrap();
            w.simulate_click(button.center(), Default::default());
            w.run_until_parked();
            w.update(|_, cx| {
                assert!(owner.read(cx).popup.is_none());
                assert_eq!(
                    cx.read_from_clipboard().unwrap().text().unwrap(),
                    "One\n\nTwo"
                );
            });
        }
    }

    #[test]
    fn single_file_preserves_whitespace_and_incomplete_or_replaced_files_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes");
        let text = format!("\n{}🪷\r\n", "a".repeat(8190));
        fs::write(&path, &text).unwrap();
        let mut shelf = Shelf::default();
        shelf.add(std::slice::from_ref(&path));
        shelf.apply_scan(shelf.scan()());
        let sources = shelf.batch();
        assert_eq!(combined(&sources), text);
        fs::write(&path, b"partial text\xef").unwrap();
        assert!(combined(&sources).is_empty());
        fs::rename(&path, dir.path().join("old")).unwrap();
        fs::write(path, "replacement").unwrap();
        assert!(combined(&sources).is_empty());
    }
}
