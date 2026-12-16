use std::{
    collections::BTreeMap,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

use gpui::{App, ClipboardItem, Context, Window, prelude::*};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSWorkspace};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSURL};
use serde::{Deserialize, Serialize};

use super::{activation::Activation, view};
use crate::{
    ShelfWindow, Sort,
    settings::{COLORS, Settings},
};

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum FileClick {
    #[default]
    Reveal,
    Open,
    Preview,
    None,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum BorderClick {
    #[default]
    Edge,
    Corner,
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interaction {
    pub file: FileClick,
    pub border: BorderClick,
    pub sort: Sort,
    pub smart_names: bool,
    pub align: bool,
    pub move_aside: bool,
    pub auto_color: bool,
    pub own_space: bool,
    pub collapse: bool,
    pub submenu: BTreeMap<String, bool>,
}

impl Default for Interaction {
    fn default() -> Self {
        Self {
            file: FileClick::Reveal,
            border: BorderClick::Edge,
            sort: Sort::Added,
            smart_names: true,
            align: false,
            move_aside: false,
            auto_color: false,
            own_space: false,
            collapse: false,
            submenu: BTreeMap::new(),
        }
    }
}

impl Interaction {
    pub fn get(cx: &App) -> Option<&Self> {
        cx.try_global::<Activation>().map(|a| &a.interaction)
    }

    pub fn in_submenu(&self, key: &str) -> bool {
        self.submenu.get(key).copied().unwrap_or(matches!(
            key,
            "arc-create"
                | "arc-shelf"
                | "review"
                | "copy-paths"
                | "menu-text"
                | "menu-rename-files"
                | "menu-info"
                | "menu-trash"
        ))
    }

    pub fn apply_defaults(
        &self,
        shelf: &mut ShelfWindow,
        window: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        shelf.shelf.sort = self.sort;
        shelf.set_settings(
            Settings {
                color: self.color(cx),
                own_space: self.own_space,
                ..Default::default()
            },
            window,
            cx,
        );
    }

    fn color(&self, cx: &App) -> usize {
        if !self.auto_color {
            return 0;
        }
        let mut used = [0; COLORS.len()];
        for handle in cx.windows() {
            if let Some(other) = handle
                .downcast::<ShelfWindow>()
                .and_then(|h| h.read(cx).ok())
            {
                used[other.settings.color] += 1;
            }
        }
        (1..COLORS.len())
            .min_by_key(|&i| used[i])
            .unwrap_or_default()
    }

    pub(super) fn refresh_open(&self, previous: &Self, language_changed: bool, cx: &mut App) {
        let titles = language_changed || self.smart_names != previous.smart_names;
        let sort = self.sort != previous.sort;
        let color = self.auto_color != previous.auto_color;
        let space = self.own_space != previous.own_space;
        let collapse = self.collapse && !previous.collapse;
        if !(titles || sort || color || space || collapse) {
            return;
        }
        for handle in cx
            .windows()
            .into_iter()
            .filter_map(|w| w.downcast::<ShelfWindow>())
        {
            let _ = handle.update(cx, |shelf, window, cx| {
                if sort && !shelf.overrides.sort {
                    shelf.shelf.sort_by(self.sort);
                }
                let mut settings = shelf.settings.clone();
                if color && !shelf.overrides.color {
                    settings.color = self.color(cx);
                }
                if space && !shelf.overrides.space {
                    settings.own_space = self.own_space;
                }
                shelf.set_settings(settings, window, cx);
                if titles && shelf.settings.name.is_empty() {
                    shelf.refresh_title(window, cx);
                }
                if collapse
                    && !window.is_window_active()
                    && shelf.action_panel.is_none()
                    && shelf.expanded
                    && shelf.outgoing.is_none()
                {
                    shelf.toggle(window, cx);
                }
                cx.notify();
            });
        }
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Overrides {
    pub color: bool,
    pub space: bool,
    pub sort: bool,
}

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

pub fn align_on_release(window: &Window, cx: &App) {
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
                .filter(|handle| {
                    handle.window_id() != id && handle.downcast::<ShelfWindow>().is_some()
                })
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

    #[test]
    fn preferences_upgrade_and_menu_defaults_round_trip() {
        let mut prefs: Activation =
            serde_json::from_str(r#"{"shake":false,"interaction":{"align":true}}"#).unwrap();
        assert!(!prefs.shake);
        assert!(prefs.interaction.align && prefs.interaction.smart_names);
        assert!(!prefs.interaction.in_submenu("paste"));
        assert!(prefs.interaction.in_submenu("copy-paths"));
        assert!(prefs.interaction.in_submenu("menu-text"));
        assert!(prefs.interaction.in_submenu("arc-create"));
        assert!(prefs.interaction.in_submenu("menu-rename-files"));
        assert!(prefs.interaction.in_submenu("menu-info"));
        assert!(prefs.interaction.in_submenu("menu-trash"));
        assert!(!prefs.interaction.in_submenu("reveal"));
        assert!(!prefs.interaction.in_submenu("quick-look"));
        prefs.interaction.submenu.insert("paste".into(), true);
        prefs.interaction.sort = Sort::Largest;
        prefs.language = "de".into();
        let other: Activation =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(other, prefs);
        assert!(other.interaction.in_submenu("paste"));
    }

    #[gpui::test]
    fn live_defaults_update_open_shelves_except_manual_choices(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::history::install(cx, dir.path().join("history.json"));
            cx.set_global(Activation::default());
            crate::open_shelf(cx);
            crate::open_shelf(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let handles = cx.windows();
            let a = handles[0].downcast::<ShelfWindow>().unwrap();
            let b = handles[1].downcast::<ShelfWindow>().unwrap();
            a.update(cx, |v, w, cx| {
                v.collect(&[dir.path().join("z"), dir.path().join("a")], w, cx);
            })
            .unwrap();
            b.update(cx, |v, w, cx| {
                v.perform(crate::ShelfAction::Sort(Sort::Largest), w, cx);
                v.apply_settings(
                    Settings {
                        name: "Mine".to_owned(),
                        color: 2,
                        own_space: true,
                        ..Default::default()
                    },
                    w,
                    cx,
                );
            })
            .unwrap();
            Activation::edit(cx, |p| {
                p.interaction.sort = Sort::Name;
                p.interaction.auto_color = true;
                p.interaction.own_space = true;
                p.interaction.smart_names = false;
            });
            let shelf = a.read(cx).unwrap();
            assert_eq!(shelf.shelf.items[0].name(), "a");
            assert!(shelf.settings.own_space);
            assert!(![0, 2].contains(&shelf.settings.color));
            assert_eq!(b.read(cx).unwrap().shelf.sort, Sort::Largest);
            Activation::edit(cx, |p| p.interaction = Interaction::default());
            let shelf = a.read(cx).unwrap();
            assert_eq!(shelf.shelf.items[0].name(), "z");
            assert_eq!(shelf.settings.color, 0);
            assert!(!shelf.settings.own_space);
            let custom = b.read(cx).unwrap();
            assert_eq!(custom.title, "Mine");
            assert_eq!(custom.shelf.sort, Sort::Largest);
            assert_eq!(custom.settings.color, 2);
            assert!(custom.settings.own_space);
        });
    }

    #[gpui::test]
    #[ignore = "Changes the process language. Run serially."]
    fn language_changes_update_open_and_recent_shelves(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::history::install(cx, dir.path().join("history.json"));
            cx.set_global(Activation::default());
            crate::open_shelf(cx);
            crate::open_shelf(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            for (i, handle) in cx.windows().into_iter().enumerate() {
                handle
                    .downcast::<ShelfWindow>()
                    .unwrap()
                    .update(cx, |shelf, window, cx| {
                        shelf.collect(&[dir.path().join(i.to_string())], window, cx);
                        if i == 0 {
                            window.remove_window();
                        }
                    })
                    .unwrap();
            }
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let handle = cx.windows()[0].downcast::<ShelfWindow>().unwrap();
            for (tag, label) in [("de", "Allgemein"), ("ar", "عام"), ("en", "General")] {
                Activation::edit(cx, |p| p.language = tag.into());
                assert_eq!(crate::i18n::tr("general"), label);
                assert_eq!(crate::i18n::rtl(), tag == "ar");
                let title = crate::i18n::counted("file-count", 1);
                assert_eq!(handle.read(cx).unwrap().title, title);
                assert_eq!(crate::history::entries(cx)[0].title, title);
            }
        });
    }

    #[gpui::test]
    fn defaults_do_not_replace_restored_sort_color_space_or_manual_title(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::history::install(cx, dir.path().join("history.json"));
            cx.set_global(Activation {
                interaction: Interaction {
                    sort: Sort::Name,
                    auto_color: true,
                    own_space: true,
                    ..Default::default()
                },
                ..Default::default()
            });
            crate::open_shelf(cx);
            crate::open_shelf(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let handles = cx.windows();
            let a = handles[0].downcast::<ShelfWindow>().unwrap();
            let b = handles[1].downcast::<ShelfWindow>().unwrap();
            assert_ne!(
                a.read(cx).unwrap().settings.color,
                b.read(cx).unwrap().settings.color
            );
            assert!(a.read(cx).unwrap().settings.own_space);
            assert_eq!(a.read(cx).unwrap().shelf.sort, Sort::Name);
            a.update(cx, |v, window, cx| {
                v.collect(&[dir.path().join("offline")], window, cx);
                v.apply_settings(
                    Settings {
                        name: "Mine".to_owned(),
                        ..Default::default()
                    },
                    window,
                    cx,
                );
                window.remove_window();
            })
            .unwrap();
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let prefs = &mut cx.global_mut::<Activation>().interaction;
            prefs.sort = Sort::Largest;
            crate::history::reopen(0, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            Activation::edit(cx, |p| p.interaction.smart_names = false);
            let restored = cx
                .windows()
                .into_iter()
                .find_map(|h| {
                    let v = h.downcast::<ShelfWindow>()?.read(cx).ok()?;
                    (!v.shelf.items.is_empty()).then_some(v)
                })
                .unwrap();
            assert_eq!(restored.title, "Mine");
            assert_eq!(restored.shelf.sort, Sort::Name);
            assert_eq!(restored.settings.color, 0);
            assert!(!restored.settings.own_space);
        });
    }
}
