use super::*;
use gpui::{FileDropEvent, TestAppContext, point};

#[gpui::test]
fn accepts_separate_drops_and_reviews_the_batch(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let position = point(px(95.), px(90.));
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let file = first.path().join("test.txt");
    std::fs::write(&file, "first").unwrap();
    for path in [file.clone(), second.path().to_owned()] {
        cx.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths([path].into_iter().collect()),
        });
        cx.simulate_event(FileDropEvent::Pending { position });
        cx.simulate_event(FileDropEvent::Submit { position });
    }
    assert_eq!(
        view.read_with(cx, |view, _| view.shelf.batch()),
        [(file.clone(), false), (second.path().to_owned(), true)]
    );

    cx.simulate_click(point(px(99.), px(182.)), Default::default());
    assert!(view.read_with(cx, |view, _| view.expanded));
    cx.simulate_resize(panel_size(true));
    cx.simulate_click(point(px(78.), px(70.)), Default::default());
    cx.simulate_click(point(px(340.), px(27.)), Default::default());
    assert!(view.read_with(cx, |view, _| view.grid));
    assert_eq!(
        view.read_with(cx, |view, _| view.shelf.batch()),
        [(file, false)]
    );
    cx.simulate_click(point(px(26.), px(27.)), Default::default());
    assert!(!view.read_with(cx, |view, _| view.expanded));
    assert_eq!(view.read_with(cx, |view, _| view.shelf.batch().len()), 2);
}

#[gpui::test]
fn shelf_actions_clear_only_references(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_owned();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.collect(std::slice::from_ref(&path), window, cx)
        });
    });
    let menu = point(px(175.), px(23.));
    cx.simulate_click(menu, Default::default());
    assert!(view.read_with(cx, |v, _| v.menu_open));
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |v, _| v.menu_open));
    cx.simulate_click(menu, Default::default());
    cx.simulate_click(point(px(90.), px(120.)), Default::default());
    assert!(view.read_with(cx, |v, _| v.shelf.items.is_empty() && !v.menu_open));
    assert!(path.exists());
}

#[cfg(not(windows))]
#[gpui::test]
fn dragging_the_icon_does_not_open_or_clear_the_shelf(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let dir = tempfile::tempdir().unwrap();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.collect(&[dir.path().to_owned()], window, cx)
        });
    });
    let icon = point(px(98.), px(94.));
    cx.simulate_mouse_down(icon, MouseButton::Left, Default::default());
    let moved = point(px(80.), px(98.));
    cx.simulate_mouse_move(moved, MouseButton::Left, Default::default());
    assert!(cx.update(|_, cx| cx.has_active_drag()));
    cx.simulate_mouse_up(moved, MouseButton::Left, Default::default());
    assert!(view.read_with(cx, |v, _| !v.expanded && v.shelf.items.len() == 1));
}

#[test]
fn grip_grows_on_press_and_fades_only_after_movement_stops() {
    let pressed = Instant::now();
    let at = |ms| pressed + Duration::from_millis(ms);
    let mut grip = Grip {
        pressed,
        last_move: pressed,
    };
    assert!(grip.intensity(pressed) < grip.intensity(at(95)));
    assert!(grip.intensity(at(95)) < grip.intensity(at(190)));
    assert_eq!(grip.intensity(at(190)), 1.);
    grip.last_move = at(500);
    assert_eq!(grip.intensity(at(1000)), 1.);
    assert!(grip.intensity(at(1100)) > grip.intensity(at(1250)));
    assert_eq!(grip.intensity(at(1400)), 0.);
}

#[gpui::test]
fn hovering_does_not_activate_the_grip(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    cx.simulate_mouse_move(point(px(84.), px(104.)), None, Default::default());
    assert!(view.read_with(cx, |v, _| v.grip.is_none()));
}

#[gpui::test]
fn pasting_files_and_folders_adds_each_path_once(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let file = tempfile::NamedTempFile::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = [file.path().to_owned(), dir.path().to_owned()];
    cx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                paths.iter().cloned().collect(),
            ))],
        });
    });
    cx.simulate_keystrokes("ctrl-v ctrl-v");
    assert_eq!(
        view.read_with(cx, |v, _| v.shelf.batch()),
        [(paths[0].clone(), false), (paths[1].clone(), true)]
    );
}
