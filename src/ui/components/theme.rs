use gpui::{Window, WindowAppearance};

// Each root installs one listener. GPUI stores it on the window and drops
// it with that window, including when a closed pin is restored later.
pub(crate) fn follow_system(window: &Window) {
    window
        .observe_window_appearance(|window, _| window.refresh())
        .detach();
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
// Palette consumers receive only a Window. Mirror the profile on its UI thread.
thread_local! { static CURRENT:std::cell::Cell<Theme>=const {std::cell::Cell::new(Theme::System)}; }
impl Theme {
    pub(crate) fn apply(self, _cx: &gpui::App) {
        CURRENT.set(self);
        #[cfg(target_os = "macos")]
        if !_cx.is_test() {
            crate::macos::bundle::appearance(self);
        }
    }
}
pub(crate) fn dark(window: &Window) -> bool {
    match CURRENT.get() {
        Theme::System => is_dark(window.appearance()),
        Theme::Light => false,
        Theme::Dark => true,
    }
}

fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Palette {
    pub dark: bool,
    pub background: u32,
    pub surface: u32,
    pub group: u32,
    pub text: u32,
    pub secondary: u32,
    pub disabled: u32,
    pub focus: u32,
    pub danger: u32,
    pub segment: u32,
    // These are translucent RGBA overlays. The other roles are opaque RGB.
    pub border: u32,
    pub control: u32,
    pub hover: u32,
    pub pressed: u32,
    pub selected: u32,
    pub scrim: u32,
}

pub(crate) const PRIMARY: u32 = 0x0071ec;
pub(super) const PRIMARY_HOVER: u32 = 0x006be2;
pub(crate) const ON_PRIMARY: u32 = 0xffffff;
// A neutral overlay adapts to both GPUI and native translucent form surfaces.
pub(crate) const CARD: u32 = 0x88889013;
pub(crate) const FOCUS: u32 = 0x2483ee;

impl Palette {
    pub fn window(window: &Window) -> Self {
        Self::new(dark(window))
    }

    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                background: 0x252527,
                surface: 0x29292c,
                group: 0x353538,
                text: 0xf6f6f7,
                secondary: 0xd8d8dd,
                disabled: 0x96969c,
                focus: 0x78baff,
                danger: 0xff807b,
                segment: 0x606065,
                border: 0xffffff35,
                control: 0xffffff19,
                hover: 0xffffff24,
                pressed: 0xffffff3b,
                selected: 0x2879d654,
                scrim: 0x00000045,
            }
        } else {
            Self {
                dark,
                background: 0xffffff,
                surface: 0xfafafa,
                group: 0xf2f2f3,
                text: 0x202023,
                secondary: 0x414145,
                disabled: 0x737379,
                focus: 0x0764cc,
                danger: 0xb82e2c,
                segment: 0xffffff,
                border: 0x0000002a,
                control: 0x00000015,
                hover: 0x00000023,
                pressed: 0x00000033,
                selected: 0x297ff62b,
                scrim: 0x0000000c,
            }
        }
    }

    pub fn shelf(self, accent: Option<u32>) -> ShelfSurface {
        let base = if self.dark { 0x232327 } else { 0xf6f6f8 };
        let alpha = crate::platform::shelf::surface_alpha(self.dark);
        let fill = gpui::rgba((base << 8) | alpha);
        match accent {
            // Tint the backing, keeping the exact accent on the rim.
            Some(color) => ShelfSurface {
                fill: fill.blend(gpui::rgba((color << 8) | 0x33)),
                border: gpui::rgb(color),
            },
            None => ShelfSurface {
                fill,
                border: gpui::rgba(self.border),
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ShelfSurface {
    pub fill: gpui::Rgba,
    pub border: gpui::Rgba,
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, IntoElement, Render, TestAppContext, div, rgb, rgba};

    #[test]
    fn appearance_maps_both_vibrant_variants_to_their_system_palette() {
        use WindowAppearance::*;
        for (appearance, expected) in [
            (Dark, true),
            (VibrantDark, true),
            (Light, false),
            (VibrantLight, false),
        ] {
            let colors = Palette::new(is_dark(appearance));
            assert_eq!(colors.dark, expected);
            assert_eq!(colors.text > colors.background, expected);
            assert_ne!(colors.text, colors.disabled);
            assert_ne!(colors.control, colors.hover);
            assert_ne!(colors.hover, colors.selected);
        }
    }

    fn luminance(c: gpui::Rgba) -> f32 {
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }

    #[test]
    fn primary_button_text_contrast() {
        for background in [PRIMARY, PRIMARY_HOVER] {
            let ratio = (luminance(rgb(ON_PRIMARY)) + 0.05) / (luminance(rgb(background)) + 0.05);
            assert!(ratio >= 4.5, "primary contrast {background:06x} {ratio:.4}");
        }
    }

    #[test]
    fn accent_keeps_its_rim_and_legible_shelf_labels() {
        for dark in [false, true] {
            let colors = Palette::new(dark);
            for accent in crate::settings::COLORS {
                let panel = colors.shelf(Some(accent));
                assert_eq!(panel.border, rgb(accent));
                let body = rgb(colors.surface).blend(panel.fill);
                for bg in [
                    body,
                    body.blend(rgba(colors.selected)),
                    body.blend(rgba(colors.hover)),
                ] {
                    for label in [colors.text, colors.secondary] {
                        let a = luminance(bg) + 0.05;
                        let b = luminance(rgb(label)) + 0.05;
                        let ratio = a.max(b) / a.min(b);
                        assert!(
                            ratio >= 4.5,
                            "dark={dark}, accent={accent:x}, label={label:x}, contrast={ratio}"
                        );
                    }
                }
            }
        }
    }

    #[gpui::test]
    fn idle_appearance_event_repaints_only_the_affected_window(cx: &mut TestAppContext) {
        struct Probe(usize);
        impl Render for Probe {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.0 += 1;
                div()
            }
        }
        let mut open = || {
            cx.add_window(|w, _| {
                follow_system(w);
                Probe(0)
            })
        };
        let first = open();
        let other = open();
        cx.run_until_parked();
        let snapshot =
            |cx: &mut TestAppContext| [first, other].map(|h| h.read_with(cx, |v, _| v.0).unwrap());
        for h in [first, other, first] {
            let before = snapshot(cx);
            // GPUI 0.3 exposes this test event through the same platform
            // appearance callback. Its direct color simulator is crate-private.
            cx.simulate_window_decorations_change(h.into(), gpui::Decorations::Server);
            cx.run_until_parked();
            let after = snapshot(cx);
            for (i, current) in [first, other].into_iter().enumerate() {
                assert_eq!(after[i], before[i] + usize::from(h == current));
            }
        }
    }
}
