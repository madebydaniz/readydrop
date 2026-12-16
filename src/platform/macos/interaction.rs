use std::{
    collections::BTreeMap,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

use crate::settings::interaction::{BorderClick, FileClick, Interaction};
use gpui::{App, ClipboardItem, Window, prelude::*};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSWorkspace};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSURL};

use super::view;
#[cfg(test)]
use crate::ShelfWindow;
#[cfg(test)]
use crate::settings::activation::Activation;

pub fn file_click(paths: Vec<PathBuf>, cx: &mut App) {
    let Some(prefs) = Interaction::get(cx) else {
        return;
    };
    match prefs.file {
        FileClick::Reveal => reveal(paths, cx),
        FileClick::Preview => quick_look(paths, cx),
        FileClick::Open => {
            for path in paths {
                cx.open_with_system(&path);
            }
        }
        FileClick::None => {}
    }
}

pub fn reveal(paths: Vec<PathBuf>, cx: &App) {
    if paths.is_empty() {
        return;
    }
    // Finder may run a nested event loop. Let GPUI release the app before calling it.
    cx.foreground_executor()
        .spawn(async move { reveal_in_finder(&paths) })
        .detach();
}

fn reveal_in_finder(paths: &[PathBuf]) {
    let mut folders = BTreeMap::<_, Vec<_>>::new();
    for path in paths {
        if let Some(url) = NSURL::from_file_path(path) {
            folders.entry(path.parent()).or_default().push(url);
        }
    }
    for urls in folders.into_values() {
        #[cfg(test)]
        if tests::capture_selection(&urls) {
            continue;
        }
        NSWorkspace::sharedWorkspace()
            .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
    }
}

pub fn quick_look(paths: Vec<PathBuf>, cx: &App) {
    if !paths.is_empty() {
        cx.background_spawn(async move {
            let _ = Command::new("/usr/bin/qlmanage")
                .arg("-p")
                .args(paths)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        })
        .detach();
    }
}

pub fn copy_paths(paths: &[PathBuf], cx: &mut App) {
    if !paths.is_empty() {
        let text = paths
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

fn placement(frame: NSRect, screen: NSRect, action: BorderClick) -> NSPoint {
    let axis = |pos: f64, size: f64, start: f64, span: f64| {
        let end = (start + span - size).max(start);
        if pos - start <= end - pos { start } else { end }
    };
    let NSPoint { x, y } = frame.origin;
    let left = axis(x, frame.size.width, screen.origin.x, screen.size.width);
    let bottom = axis(y, frame.size.height, screen.origin.y, screen.size.height);
    match action {
        BorderClick::None => frame.origin,
        BorderClick::Edge if (x - left).abs() <= (y - bottom).abs() => NSPoint::new(left, y),
        BorderClick::Edge => NSPoint::new(x, bottom),
        BorderClick::Corner => NSPoint::new(left, bottom),
    }
}

pub fn move_to(
    window: &Window,
    cx: &App,
    action: BorderClick,
    transition: &mut Option<super::Transition>,
) {
    if action == BorderClick::None {
        return;
    }
    let Some(panel) = view(window).and_then(|v| v.window()) else {
        return;
    };
    let Some(screen) = panel.screen() else { return };
    // A fast drop can arrive before the opening animation has reached its final size.
    if let Some(active) = transition {
        active.to.origin = placement(active.to, screen.visibleFrame(), action);
        return;
    }
    let mut frame = panel.frame();
    frame.origin = placement(frame, screen.visibleFrame(), action);
    let animate = !cx.reduce_motion();
    cx.foreground_executor()
        .spawn(async move {
            if panel.isVisible() {
                panel.setFrame_display_animate(frame, true, animate);
            }
        })
        .detach();
}

fn snap(frame: NSRect, other: NSRect) -> NSPoint {
    let axis = |pos: f64, size: f64, start: f64, span: f64| {
        [
            start,
            start + span - size,
            start - size - 8.,
            start + span + 8.,
        ]
        .into_iter()
        .find(|p| (*p - pos).abs() <= 10.)
        .unwrap_or(pos)
    };
    NSPoint::new(
        axis(
            frame.origin.x,
            frame.size.width,
            other.origin.x,
            other.size.width,
        ),
        axis(
            frame.origin.y,
            frame.size.height,
            other.origin.y,
            other.size.height,
        ),
    )
}

pub fn align_on_release<V: gpui::Render>(window: &Window, cx: &App) {
    let Some(panel) = view(window).and_then(|v| v.window()) else {
        return;
    };
    let start = panel.frame();
    let id = window.window_handle().window_id();
    cx.spawn(async move |cx| {
        while NSEvent::pressedMouseButtons() & 1 != 0 {
            cx.background_executor()
                .timer(Duration::from_millis(32))
                .await;
        }
        let frame = panel.frame();
        if !panel.isVisible()
            || frame == start
            || NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Command)
        {
            return;
        }
        let Some(screen) = panel.screen() else { return };
        let visible = screen.visibleFrame();
        let other_frames = cx.update(|cx| {
            cx.windows()
                .into_iter()
                .filter(|handle| handle.window_id() != id && handle.downcast::<V>().is_some())
                .filter_map(|handle| {
                    handle
                        .update(cx, |_, window, _| {
                            let other = view(window)?.window()?;
                            (other.isVisible()
                                && other.isOnActiveSpace()
                                && other.screen().as_deref() == Some(&screen))
                            .then(|| other.frame())
                        })
                        .ok()
                        .flatten()
                })
                .collect::<Vec<_>>()
        });
        for other in other_frames {
            let pt = snap(frame, other);
            if pt != frame.origin
                && pt.x >= visible.origin.x
                && pt.y >= visible.origin.y
                && pt.x + frame.size.width <= visible.origin.x + visible.size.width
                && pt.y + frame.size.height <= visible.origin.y + visible.size.height
            {
                panel.setFrameOrigin(pt);
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use objc2_foundation::NSSize;

    thread_local! {
        static SELECTIONS: std::cell::RefCell<Option<Vec<Vec<PathBuf>>>> = const { std::cell::RefCell::new(None) };
    }

    pub(super) fn capture_selection(urls: &[objc2::rc::Retained<NSURL>]) -> bool {
        SELECTIONS.with_borrow_mut(|record| {
            record.as_mut().is_some_and(|selections| {
                selections.push(urls.iter().map(|url| url.to_file_path().unwrap()).collect());
                true
            })
        })
    }

    #[gpui::test]
    fn finder_reveal_waits_until_gpui_releases_the_app(cx: &mut TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        SELECTIONS.set(Some(Vec::new()));
        cx.update(|cx| {
            let mut prefs = Activation::default();
            prefs.interaction.file = FileClick::Reveal;
            cx.set_global(prefs);
            file_click(vec![path.clone()], cx);
            SELECTIONS.with_borrow(|record| assert!(record.as_ref().unwrap().is_empty()));
        });
        cx.run_until_parked();
        assert_eq!(SELECTIONS.take().unwrap(), [vec![path]]);
    }

    #[gpui::test]
    fn compact_double_click_reveals_all_available_files_by_folder(cx: &mut TestAppContext) {
        use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, point, px};

        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("Desktop");
        let b = dir.path().join("Output");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let files = [
            a.join("First file.txt"),
            b.join("First file.txt"),
            a.join("Last.txt"),
        ];
        for path in &files {
            std::fs::write(path, "example").unwrap();
        }
        let mut prefs = Activation::default();
        prefs.interaction.file = FileClick::None;
        cx.update(|cx| cx.set_global(prefs));
        let (view, panel) = cx.add_window_view(ShelfWindow::new);
        panel.simulate_resize(crate::panel_size(false));
        panel.update(|window, cx| {
            view.update(cx, |shelf, cx| {
                let mut paths = files.to_vec();
                paths.push(a.join("offline"));
                shelf.collect(&paths, window, cx);
                shelf.shelf.items[0].selected = true;
            });
        });
        panel.run_until_parked();
        let expected = vec![
            vec![files[0].clone(), files[2].clone()],
            vec![files[1].clone()],
        ];
        SELECTIONS.set(Some(Vec::new()));
        panel.simulate_click(point(px(99.), px(94.)), Default::default());
        assert!(SELECTIONS.take().unwrap().is_empty());
        for (x, reveal) in [(99., true), (32., true), (5., false)] {
            let position = point(px(x), px(94.));
            SELECTIONS.set(Some(Vec::new()));
            panel.simulate_event(MouseDownEvent {
                position,
                button: MouseButton::Left,
                click_count: 2,
                modifiers: Default::default(),
                first_mouse: false,
            });
            panel.simulate_event(MouseUpEvent {
                position,
                button: MouseButton::Left,
                click_count: 2,
                modifiers: Default::default(),
            });
            panel.run_until_parked();
            let selections = SELECTIONS.take().unwrap();
            if reveal {
                assert_eq!(selections, expected, "x = {x}");
            } else {
                assert!(selections.is_empty());
            }
        }
        assert!(view.read_with(panel, |v, _| !v.expanded && v.shelf.items.len() == 4));
    }

    #[test]
    fn placement_uses_nearest_edge_or_corner_on_offset_screen() {
        let screen = NSRect::new(NSPoint::new(-1200., 30.), NSSize::new(1200., 800.));
        let frame = NSRect::new(NSPoint::new(-300., 50.), NSSize::new(200., 200.));
        assert_eq!(placement(frame, screen, BorderClick::None), frame.origin);
        assert_eq!(
            placement(frame, screen, BorderClick::Corner),
            NSPoint::new(-200., 30.)
        );
        assert_eq!(
            placement(frame, screen, BorderClick::Edge),
            NSPoint::new(-300., 30.)
        );
        let other = NSRect::new(NSPoint::new(-507., 57.), frame.size);
        assert_eq!(snap(frame, other), NSPoint::new(-299., 57.));
        let far = NSRect::new(NSPoint::new(-800., 400.), frame.size);
        assert_eq!(snap(frame, far), frame.origin);
    }
}
