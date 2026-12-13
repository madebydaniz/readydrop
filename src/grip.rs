use std::{f32::consts::TAU, time::Instant};

use gpui::{Context, Window, div, prelude::*, px, rgb};

#[derive(Default)]
pub struct Grip {
    hovered: bool,
    held: bool,
    pressed: Option<Instant>,
    moved: Option<Instant>,
    started: Option<Instant>,
    frame: Option<Instant>,
    opacity: f32,
    width: f32,
}

impl Grip {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_bounds(window, |grip, _, cx| {
            if grip.held {
                grip.moved = Some(Instant::now());
                cx.notify();
            }
        })
        .detach();
        Self::default()
    }

    pub fn hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.hovered = hovered;
        cx.notify();
    }

    pub fn press(&mut self, cx: &mut Context<Self>) {
        self.pressed = Some(Instant::now());
        self.held = true;
        cx.notify();
    }

    pub fn release(&mut self, cx: &mut Context<Self>) {
        if self.held {
            self.held = false;
            cx.notify();
        }
    }

    fn advance(&mut self, now: Instant, reduced: bool) -> bool {
        let recent =
            |instant: Option<Instant>| instant.is_some_and(|t| (now - t).as_millis() < 240);
        let moving = recent(self.moved);
        let pressed = self.held || recent(self.pressed) || moving;
        let visible = pressed || self.hovered;
        if !visible && self.opacity < 0.003 {
            *self = Self::default();
            return false;
        }
        let start = *self.started.get_or_insert(now);
        let pulse = if reduced {
            0.
        } else {
            ((now - start).as_secs_f32() * TAU / 1.8).sin()
        };
        let opacity = if pressed {
            0.90 + 0.08 * pulse
        } else if self.hovered {
            0.30 + 0.08 * pulse
        } else {
            0.
        };
        let width = if moving {
            46. + 6. * pulse
        } else if pressed {
            35.
        } else if self.hovered {
            24.
        } else {
            12.
        };
        let dt = self
            .frame
            .replace(now)
            .map_or(1. / 60., |last| (now - last).as_secs_f32());
        let factor = if reduced {
            1.
        } else {
            1. - (-dt * if pressed { 20. } else { 13. }).exp()
        };
        self.opacity += (opacity - self.opacity) * factor;
        self.width += (width - self.width) * factor;
        !reduced || (!self.held && pressed) || moving
    }
}

impl Render for Grip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // AppKit can consume mouse-up when it takes over a native window move.
        #[cfg(target_os = "macos")]
        if self.held && objc2_app_kit::NSEvent::pressedMouseButtons() & 1 == 0 {
            self.held = false;
        }
        if self.advance(Instant::now(), cx.reduce_motion()) {
            window.request_animation_frame();
        }
        div()
            .absolute()
            .top(px(5.))
            .w(px(self.width))
            .h(px(4.))
            .rounded_full()
            .bg(rgb(0x26262a))
            .opacity(self.opacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulses_on_hover_brightens_on_press_and_stretches_during_movement() {
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let mut grip = Grip {
            hovered: true,
            ..Default::default()
        };
        for ms in 0..=1800 {
            grip.advance(at(ms), false);
            if ms == 450 {
                assert!(grip.opacity > 0.35);
            }
            if ms == 1350 {
                assert!(grip.opacity < 0.25);
            }
        }
        assert!((0.2..0.4).contains(&grip.opacity));
        grip.held = true;
        grip.advance(at(2000), false);
        assert!(grip.opacity > 0.8);
        let width = grip.width;
        grip.moved = Some(at(2100));
        grip.advance(at(2200), false);
        assert!(grip.width > width);
        grip.held = false;
        grip.hovered = false;
        grip.advance(at(3100), false);
        assert!(!grip.advance(at(3200), false));
        assert_eq!(grip.opacity, 0.);
    }

    #[test]
    fn reduced_motion_uses_a_static_indicator() {
        let mut grip = Grip {
            hovered: true,
            ..Default::default()
        };
        assert!(!grip.advance(Instant::now(), true));
        assert_eq!(grip.opacity, 0.3);
    }
}
