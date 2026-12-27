use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use crate::{
    i18n::tr,
    settings::activation::{Activation, Modifier, Position, Sensitivity},
};
use block2::RcBlock;
use gpui::{App, Bounds, DisplayId, Pixels, Point, Size, point, px};
use objc2_app_kit::{
    NSAlert, NSEvent, NSEventMask, NSEventModifierFlags, NSPasteboard, NSPasteboardNameDrag,
    NSScreen, NSWorkspace,
};
use objc2_foundation::{MainThreadMarker, NSNumber, NSString, NSUserDefaults, ns_string};
pub(crate) fn load() -> Option<String> {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(ns_string!("ReadyDropActivation"))
        .map(|s| s.to_string())
}
pub(crate) fn save(json: &str) {
    // NSString is a property list value.
    unsafe {
        NSUserDefaults::standardUserDefaults().setObject_forKey(
            Some(&NSString::from_str(json)),
            ns_string!("ReadyDropActivation"),
        )
    }
}

fn follow_motion_preference(cx: &mut App) {
    use objc2_app_kit::NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification;
    use objc2_foundation::{NSNotification, NSOperationQueue};

    let workspace = NSWorkspace::sharedWorkspace();
    cx.set_reduce_motion(workspace.accessibilityDisplayShouldReduceMotion());
    let center = workspace.notificationCenter();
    let app = cx.to_async();
    let changed = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
        app.spawn(async move |cx| {
            let reduced = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
            cx.update(|cx| cx.set_reduce_motion(reduced));
        })
        .detach();
    });
    // The block accesses GPUI on the main queue only and is removed on quit.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &changed,
        )
    };
    cx.on_app_quit(move |_| {
        unsafe { center.removeObserver((*token).as_ref()) };
        async {}
    })
    .detach();
}

struct DragMonitor;
impl gpui::Global for DragMonitor {}

pub(crate) fn shake_available(cx: &App) -> bool {
    cx.has_global::<DragMonitor>()
        && cx
            .try_global::<Activation>()
            .is_some_and(|p| p.shake && p.watches("com.apple.finder"))
}

pub(crate) fn install(cx: &mut App, activate: fn(&mut App)) {
    follow_motion_preference(cx);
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
            let mut supported = false;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(25))
                    .await;
                if !super::primary_button_down() {
                    return;
                }
                if !supported {
                    if board.changeCount() == generation {
                        continue;
                    }
                    if board
                        .availableTypeFromArray(&super::clipboard::types())
                        .is_none()
                    {
                        continue;
                    }
                    supported = true;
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
                    cx.update(activate);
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
    if token.is_some() {
        cx.set_global(DragMonitor);
    }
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
        crate::platform::shelf::initial(Bounds::new(origin, size), screen)
    }
}

pub fn alert(cx: &App, title: &'static str, detail: String) {
    cx.foreground_executor()
        .spawn(async move { show_alert(title, &detail) })
        .detach();
}

pub(crate) fn confirm_recovery(detail: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&tr("app-data")));
    alert.setInformativeText(&NSString::from_str(detail));
    for label in ["cancel", "profile-recover"] {
        alert.addButtonWithTitle(&NSString::from_str(&tr(label)));
    }
    alert.runModal() == objc2_app_kit::NSAlertFirstButtonReturn + 1
}

pub fn show_alert(title: &'static str, detail: &str) {
    if let Some(mtm) = MainThreadMarker::new() {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&tr(title)));
        alert.setInformativeText(&NSString::from_str(detail));
        alert.runModal();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[gpui::test]
    fn tour_shake_needs_a_monitor_and_effective_preferences(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            assert!(!shake_available(cx));
            cx.set_global(Activation::default());
            assert!(!shake_available(cx));
            cx.set_global(DragMonitor);
            assert!(shake_available(cx));
            let prefs = cx.global_mut::<Activation>();
            prefs.hold = true;
            prefs.shake = false;
            assert!(!shake_available(cx));
            let prefs = cx.global_mut::<Activation>();
            prefs.shake = true;
            prefs
                .ignored
                .insert("com.apple.finder".into(), "Finder".into());
            assert!(!shake_available(cx));
        });
    }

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
}
