use super::*;
use gpui::{FileDropEvent, TestAppContext, point};

#[gpui::test]
fn accepts_separate_drops_and_reviews_the_batch(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, _| ShelfWindow::default());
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

    cx.simulate_click(position, Default::default());
    assert!(view.read_with(cx, |view, _| view.expanded));
    cx.simulate_resize(panel_size(true));
    cx.simulate_click(point(px(78.), px(70.)), Default::default());
    cx.simulate_click(point(px(367.), px(27.)), Default::default());
    assert!(view.read_with(cx, |view, _| view.grid));
    assert_eq!(
        view.read_with(cx, |view, _| view.shelf.batch()),
        [(file, false)]
    );
    cx.simulate_click(point(px(26.), px(27.)), Default::default());
    assert!(!view.read_with(cx, |view, _| view.expanded));
    assert_eq!(view.read_with(cx, |view, _| view.shelf.batch().len()), 2);
}
