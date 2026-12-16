use std::{
    cell::RefCell,
    collections::BTreeMap,
    time::{Duration, Instant},
};

use block2::RcBlock;
use gpui::{App, Bounds, DisplayId, Global, Pixels, Point, Size, point, px};
use objc2_app_kit::{
    NSAlert, NSEvent, NSEventMask, NSEventModifierFlags, NSPasteboard, NSPasteboardNameDrag,
    NSPasteboardTypeFileURL, NSScreen, NSWorkspace,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSNumber, NSString, NSUserDefaults, ns_string};
use serde::{Deserialize, Serialize};

use super::shortcuts::Shortcuts;
use crate::{ShelfWindow, app::recovery, clipboard_files, i18n::tr, open_window};

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Sensitivity {
    #[default]
    Standard,
    High,
    Maximum,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Modifier {
    #[default]
    Shift,
    Command,
    Control,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Position {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
    Center,
    Pointer,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Destination {
    #[default]
    New,
    Visible,
    LastClosed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Activation {
    pub shake: bool,
    pub sensitivity: Sensitivity,
    pub hold: bool,
    pub modifier: Modifier,
    pub position: Position,
    pub clipboard: Destination,
    pub ignored: BTreeMap<String, String>,
    pub shortcuts: Shortcuts,
    pub interaction: super::interaction::Interaction,
    pub language: String,
}

impl Default for Activation {
    fn default() -> Self {
        Self {
            shake: true,
            sensitivity: Sensitivity::Standard,
            hold: true,
            modifier: Modifier::Shift,
            position: Position::TopRight,
            clipboard: Destination::New,
            ignored: BTreeMap::new(),
            shortcuts: Shortcuts::default(),
            interaction: Default::default(),
            language: String::new(),
        }
    }
}

impl Global for Activation {}

impl Activation {
    pub fn load() -> Self {
        NSUserDefaults::standardUserDefaults()
            .stringForKey(ns_string!("ReadyDropActivation"))
            .and_then(|s| serde_json::from_str(&s.to_string()).ok())
            .unwrap_or_default()
    }

    pub(super) fn edit(cx: &mut App, change: impl FnOnce(&mut Self)) {
        let prefs = cx.global_mut::<Self>();
        let previous = prefs.interaction.clone();
        let language = prefs.language.clone();
        change(prefs);
        if !cfg!(test) {
            prefs.save();
        }
        let language_changed = prefs.language != language;
        let next = prefs.interaction.clone();
        if language_changed {
            super::menu::refresh_language(cx);
        }
        next.refresh_open(&previous, language_changed, cx);
    }

    pub fn save(&self) {
        let json = serde_json::to_string(self).expect("serializable activation settings");
        // NSString is a property list value.
        unsafe {
            NSUserDefaults::standardUserDefaults().setObject_forKey(
                Some(&NSString::from_str(&json)),
                ns_string!("ReadyDropActivation"),
            )
        }
    }

    fn watches(&self, source: &str) -> bool {
        (self.shake || self.hold) && !self.ignored.contains_key(source)
    }
}

pub fn install(cx: &mut App) {
    let mut settings = Activation::load();
    super::shortcuts::install(&mut settings.shortcuts, cx);
    cx.set_global(settings);
    let app = cx.to_async();
    let pending = RefCell::new(None);
    let monitor = RcBlock::new(move |_: std::ptr::NonNull<NSEvent>| {
        // Only sample while the external mouse button is down. A drag pasteboard can
        // still contain URLs from an earlier drag, so require a new generation.
        let board = NSPasteboard::pasteboardWithName(unsafe { NSPasteboardNameDrag });
        let generation = board.changeCount();
        let task = app.spawn(async move |cx| {
            let Some(settings) = cx.update(|cx| {
                let prefs = cx.global::<Activation>();
                if !prefs.shake && !prefs.hold {
                    return None;
                }
                let source = NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .and_then(|app| app.bundleIdentifier())
                    .map(|id| id.to_string())
                    .unwrap_or_default();
                prefs.watches(&source).then_some((
                    prefs.shake,
                    prefs.sensitivity,
                    prefs.hold,
                    prefs.modifier,
                ))
            }) else {
                return;
            };
            let (shake, sensitivity, hold, modifier) = settings;
            let mut gesture = Gesture::default();
            let mut files = false;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(25))
                    .await;
                if NSEvent::pressedMouseButtons() & 1 == 0 {
                    return;
                }
                if !files {
                    if board.changeCount() == generation {
                        continue;
                    }
                    let file_types = NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]);
                    if board.availableTypeFromArray(&file_types).is_none() {
                        continue;
                    }
                    files = true;
                }
                let key = match modifier {
                    Modifier::Shift => NSEventModifierFlags::Shift,
                    Modifier::Command => NSEventModifierFlags::Command,
                    Modifier::Control => NSEventModifierFlags::Control,
                };
                let held = hold && NSEvent::modifierFlags_class().contains(key);
                let p = NSEvent::mouseLocation();
                if gesture.trigger(
                    Instant::now(),
                    [p.x, p.y],
                    shake.then_some(sensitivity),
                    held,
                ) {
                    cx.update(|cx| open_window(cx, None, None, true));
                    return;
                }
            }
        });
        *pending.borrow_mut() = Some(task);
    });
    let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
        NSEventMask::LeftMouseDown,
        &monitor,
    );
    cx.on_app_quit(move |_| {
        if let Some(token) = &token {
            // The token came directly from addGlobalMonitor and is removed once.
            unsafe { NSEvent::removeMonitor(token) }
        }
        async {}
    })
    .detach();
}

#[derive(Default)]
struct Gesture {
    held_since: Option<Instant>,
    axes: [Axis; 2],
}

impl Gesture {
    fn trigger(
        &mut self,
        now: Instant,
        point: [f64; 2],
        shake: Option<Sensitivity>,
        held: bool,
    ) -> bool {
        if !held {
            self.held_since = None;
        }
        if held
            && now.duration_since(*self.held_since.get_or_insert(now)) >= Duration::from_millis(180)
        {
            return true;
        }
        let distance = match shake {
            None => return false,
            Some(Sensitivity::Standard) => 38.,
            Some(Sensitivity::High) => 25.,
            Some(Sensitivity::Maximum) => 14.,
        };
        self.axes
            .iter_mut()
            .zip(point)
            .any(|(axis, value)| axis.moved(now, value, distance))
    }
}

#[derive(Default)]
struct Axis {
    extreme: Option<f64>,
    direction: f64,
    legs: [Option<Instant>; 2],
}

impl Axis {
    fn moved(&mut self, now: Instant, value: f64, distance: f64) -> bool {
        let delta = value - *self.extreme.get_or_insert(value);
        if delta * self.direction > 0. {
            self.extreme = Some(value);
        } else if delta.abs() >= distance {
            self.extreme = Some(value);
            self.direction = delta.signum();
            // Count three alternating movements in a rolling interval, even after a long drag.
            let first = self.legs[0];
            self.legs = [self.legs[1], Some(now)];
            return first.is_some_and(|t| now.duration_since(t) < Duration::from_millis(600));
        }
        false
    }
}

fn pointer_screen() -> Option<(DisplayId, Point<Pixels>)> {
    let mouse = NSEvent::mouseLocation();
    for screen in NSScreen::screens(MainThreadMarker::new()?).iter() {
        let frame = screen.frame();
        let x = mouse.x - frame.origin.x;
        let y = mouse.y - frame.origin.y;
        if (0.0..frame.size.width).contains(&x) && (0.0..frame.size.height).contains(&y) {
            let number = screen
                .deviceDescription()
                .objectForKey(ns_string!("NSScreenNumber"))?;
            let id = number.downcast_ref::<NSNumber>()?.unsignedLongLongValue();
            return Some((
                DisplayId::new(id),
                point(px(x as f32), px((frame.size.height - y) as f32)),
            ));
        }
    }
    None
}

pub fn placement(
    cx: &App,
    size: Size<Pixels>,
    offset: Pixels,
    dragging: bool,
) -> (Option<DisplayId>, Bounds<Pixels>) {
    let pointer = pointer_screen();
    let display = pointer
        .and_then(|(id, _)| cx.find_display(id))
        .or_else(|| cx.active_display())
        .or_else(|| cx.primary_display());
    let Some(display) = display else {
        return (None, Bounds::centered(None, size, cx));
    };
    let screen = display.visible_bounds();
    let position = if dragging {
        Position::Pointer
    } else {
        cx.try_global::<Activation>().map_or_default(|p| p.position)
    };
    let cursor = pointer.map_or(screen.center(), |(_, p)| p);
    (
        Some(display.id()),
        position.bounds(screen, size, offset, cursor),
    )
}

impl Position {
    fn bounds(
        self,
        screen: Bounds<Pixels>,
        size: Size<Pixels>,
        offset: Pixels,
        cursor: Point<Pixels>,
    ) -> Bounds<Pixels> {
        let right = screen.right() - size.width;
        let bottom = screen.bottom() - size.height;
        let origin = match self {
            Self::TopRight => point(right - offset, screen.top() + offset),
            Self::TopLeft => screen.origin + point(offset, offset),
            Self::BottomRight => point(right - offset, bottom - offset),
            Self::BottomLeft => point(screen.left() + offset, bottom - offset),
            Self::Center | Self::Pointer => {
                let center = if self == Self::Center {
                    screen.center()
                } else {
                    cursor
                };
                center - point(size.width / 2., size.height / 2.)
            }
        };
        Bounds::new(
            point(
                origin.x.clamp(screen.left(), right.max(screen.left())),
                origin.y.clamp(screen.top(), bottom.max(screen.top())),
            ),
            size,
        )
    }
}

pub fn alert(cx: &App, title: &'static str, detail: String) {
    cx.foreground_executor()
        .spawn(async move { show_alert(title, &detail) })
        .detach();
}

pub fn show_alert(title: &'static str, detail: &str) {
    if let Some(mtm) = MainThreadMarker::new() {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&tr(title)));
        alert.setInformativeText(&NSString::from_str(detail));
        alert.runModal();
    }
}

pub fn paste(cx: &mut App) {
    let Some(files) = clipboard_files(cx) else {
        alert(cx, "clipboard-empty", tr("copy-first"));
        return;
    };
    match cx.global::<Activation>().clipboard {
        Destination::Visible => {
            let mut windows = cx.window_stack().unwrap_or_default();
            windows.extend(cx.windows());
            for handle in windows
                .into_iter()
                .filter_map(|w| w.downcast::<ShelfWindow>())
            {
                let added = handle.update(cx, |shelf, window, cx| {
                    let visible = super::view(window)
                        .and_then(|view| view.window())
                        .map_or_else(
                            || window.is_visible(),
                            |w| w.isVisible() && w.isOnActiveSpace(),
                        );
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
    use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, TestAppContext, size};

    #[test]
    fn shake_requires_quick_reversals_and_respects_sensitivity() {
        let start = Instant::now();
        let detect = |points: &[f64], ms, sensitivity| {
            let mut gesture = Gesture::default();
            points.iter().enumerate().any(|(i, &v)| {
                gesture.trigger(
                    start + Duration::from_millis(ms * i as u64),
                    [2., v],
                    sensitivity,
                    false,
                )
            })
        };
        use Sensitivity::*;
        assert!(!detect(&[0., 80., 130., 190., 120.], 50, Some(Standard)));
        assert!(!detect(&[0., 80., 0., 80.], 300, Some(Standard)));
        assert!(detect(&[0., 80., 0., 80.], 50, Some(Standard)));
        assert!(!detect(&[0., 30., 0., 30.], 50, Some(Standard)));
        assert!(detect(&[0., 30., 0., 30.], 50, Some(High)));
        assert!(detect(&[0., 15., 0., 15.], 50, Some(Maximum)));
        assert!(!detect(&[0., 80., 0., 80.], 50, None));
    }

    #[test]
    fn a_modifier_tap_does_not_count_as_holding_it() {
        let start = Instant::now();
        let mut gesture = Gesture::default();
        let mut press =
            |ms, held| gesture.trigger(start + Duration::from_millis(ms), [0., 0.], None, held);
        assert!(!press(0, true));
        assert!(!press(140, false));
        assert!(!press(190, true));
        assert!(!press(240, true));
        assert!(press(390, true));
    }

    #[test]
    fn activation_preferences_survive_restart_and_missing_fields() {
        let mut prefs: Activation = serde_json::from_str(r#"{"position":"BottomLeft"}"#).unwrap();
        assert_eq!(prefs.position, Position::BottomLeft);
        prefs
            .ignored
            .insert("com.example.editor".into(), "Editor".into());
        prefs.shortcuts.0[1].enabled = true;
        let saved: Activation =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(prefs, saved);
        assert!(!saved.watches("com.example.editor"));
        assert!(saved.watches("com.apple.finder"));
    }

    #[test]
    fn every_position_stays_inside_the_visible_frame() {
        let screen = Bounds::new(point(px(10.), px(25.)), size(px(960.), px(700.)));
        let size = size(px(200.), px(210.));
        for (position, x, y) in [
            (Position::TopRight, 754., 41.),
            (Position::TopLeft, 26., 41.),
            (Position::BottomRight, 754., 499.),
            (Position::BottomLeft, 26., 499.),
            (Position::Center, 390., 270.),
            (Position::Pointer, 10., 515.),
        ] {
            let bounds = position.bounds(screen, size, px(16.), point(px(2.), px(800.)));
            assert_eq!(bounds.origin, point(px(x), px(y)));
        }
    }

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
