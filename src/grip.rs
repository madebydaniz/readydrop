use std::{f32::consts::TAU, time::Instant};

use gpui::{Context, Window, div, prelude::*, px, rgb};

#[derive(Clone, Copy, Default, PartialEq)]
enum State {
    #[default]
    Hidden,
    Hover,
    Pressed,
    Dragging,
}

impl State {
    fn opacity(self, seconds: f32, reduced: bool) -> f32 {
        let pulse = if reduced {
            0.
        } else {
            (1. - (seconds * TAU / 1.8).cos()) / 2.
        };
        match self {
            Self::Hidden => 0.,
            Self::Hover => 0.30 + 0.30 * pulse,
            Self::Pressed => 0.60,
            Self::Dragging => 0.50 + 0.30 * pulse,
        }
    }
}

#[derive(Default)]
pub struct Grip {
    hovered: bool,
    state: State,
    since: Option<Instant>,
    from: f32,
}

impl Grip {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_bounds(window, |grip, _, cx| {
            if grip.state == State::Pressed {
                grip.set_state(State::Dragging, cx);
            }
        })
        .detach();
        Self::default()
    }

    fn set_state(&mut self, state: State, cx: &mut Context<Self>) {
        if state != self.state {
            let now = Instant::now();
            self.from = self.opacity(now, cx.reduce_motion());
            self.state = state;
            self.since = Some(now);
            cx.notify();
        }
    }

    fn opacity(&self, now: Instant, reduced: bool) -> f32 {
        let elapsed = self.since.map_or(0., |since| (now - since).as_secs_f32());
        let target = self.state.opacity(elapsed, reduced);
        if reduced || self.state == State::Pressed {
            return target;
        }
        let fade = (elapsed / 0.15).min(1.);
        self.from + (target - self.from) * fade * fade * (3. - 2. * fade)
    }

    fn held(&self) -> bool {
        matches!(self.state, State::Pressed | State::Dragging)
    }

    pub fn hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.hovered = hovered;
        if !self.held() {
            self.release(cx);
        }
    }

    pub fn press(&mut self, cx: &mut Context<Self>) {
        self.set_state(State::Pressed, cx);
    }

    pub fn release(&mut self, cx: &mut Context<Self>) {
        self.set_state(
            if self.hovered {
                State::Hover
            } else {
                State::Hidden
            },
            cx,
        );
    }
}

impl Render for Grip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // AppKit can consume mouse-up when it takes over a native window move.
        #[cfg(target_os = "macos")]
        if self.held() && !crate::macos::primary_button_down() {
            self.release(cx);
        }
        let now = Instant::now();
        let opacity = self.opacity(now, cx.reduce_motion());
        let fading = self
            .since
            .is_some_and(|start| (now - start).as_millis() < 150);
        let looping = matches!(self.state, State::Hover | State::Dragging);
        if (!cx.reduce_motion() && (looping || fading))
            || (cfg!(target_os = "macos") && self.held())
        {
            window.request_animation_frame();
        }
        div()
            .absolute()
            .top(px(5.))
            .w(px(24.))
            .h(px(4.))
            .rounded_full()
            .bg(rgb(crate::ui::Palette::window(window).text))
            .opacity(opacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_hover_and_drag_pulse_and_each_returns_to_its_start() {
        for (state, low, high) in [
            (State::Hidden, 0., 0.),
            (State::Hover, 0.30, 0.60),
            (State::Pressed, 0.60, 0.60),
            (State::Dragging, 0.50, 0.80),
        ] {
            for (seconds, expected) in [(0., low), (0.9, high), (1.8, low), (2.7, high)] {
                assert!((state.opacity(seconds, false) - expected).abs() < 0.001);
                assert_eq!(state.opacity(seconds, true), low);
            }
        }
    }

    #[test]
    fn even_a_short_press_is_visible_at_full_press_opacity() {
        let now = Instant::now();
        let grip = Grip {
            state: State::Pressed,
            since: Some(now),
            from: 0.3,
            ..Default::default()
        };
        assert_eq!(grip.opacity(now, false), 0.6);
    }

    #[test]
    fn release_fades_back_to_hover_without_a_jump() {
        let now = Instant::now();
        let grip = Grip {
            state: State::Hover,
            since: Some(now),
            from: 0.8,
            ..Default::default()
        };
        assert_eq!(grip.opacity(now, false), 0.8);
        let midway = grip.opacity(now + std::time::Duration::from_millis(75), false);
        assert!((0.5..0.6).contains(&midway));
        assert_eq!(grip.opacity(now, true), 0.3);
    }
}
