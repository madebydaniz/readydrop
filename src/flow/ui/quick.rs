use super::*;
use crate::{
    i18n::{counted, rtl},
    ui::target,
};
use gpui::{FontWeight, Stateful};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Show {
    Current,
    New,
    Manager,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    Axis,
    Show,
}

const AXES: [Axis; 3] = [Axis::Long, Axis::Width, Axis::Height];
const PLACES: [Show; 3] = [Show::Current, Show::New, Show::Manager];

impl Menu {
    fn labels(self) -> [&'static str; 3] {
        match self {
            Self::Axis => ["quick-long", "flow-width", "flow-height"],
            Self::Show => [
                "quick-current",
                "quick-new",
                if cfg!(target_os = "macos") {
                    "quick-finder"
                } else if cfg!(windows) {
                    "quick-explorer"
                } else {
                    "quick-manager"
                },
            ],
        }
    }
    fn selected(self, v: &Panel) -> usize {
        match self {
            Self::Axis => AXES.iter().position(|a| *a == v.step().options.axis),
            Self::Show => PLACES.iter().position(|s| *s == v.show),
        }
        .unwrap_or_default()
    }
    fn control(self, v: &Panel, cx: &Context<Panel>) -> Div {
        let (key, h) = match self {
            Self::Axis => ("quick-axis", 51.),
            Self::Show => ("quick-show", 39.),
        };
        let value = tr(self.labels()[self.selected(v)]);
        row().h(px(h)).child(label(tr(key))).child(
            target(key)
                .debug_selector(move || key.into())
                .aria_label(format!("{} · {}", tr(key), value))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(9.))
                .h(px(32.))
                .rounded(px(7.))
                .hover(|s| s.bg(rgba(0x88888818)))
                .when(rtl(), |s| s.flex_row_reverse())
                .child(value)
                .child(crate::icon("M5 9l7 7 7-7", 15., 0x88888d))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.field = None;
                    v.menu = Some(self);
                    cx.notify()
                })),
        )
    }

    fn popup(self, v: &Panel, dark: bool, cx: &Context<Panel>) -> Stateful<Div> {
        let selected = self.selected(v);
        let options = div()
            .absolute()
            .top(px(if self == Self::Axis { 100. } else { 242. }))
            .when(rtl(), |s| s.left(px(25.)))
            .when(!rtl(), |s| s.right(px(25.)))
            .bg(rgb(if dark { 0x38383c } else { 0xfefefe }))
            .border_1()
            .border_color(rgba(0x88888855))
            .shadow_lg()
            .rounded(px(12.))
            .p(px(5.))
            .w(px(196.))
            .children(self.labels().into_iter().enumerate().map(|(i, k)| {
                let name = tr(k);
                row()
                    .id(k)
                    .debug_selector(move || k.into())
                    .aria_label(name.clone())
                    .h(px(32.))
                    .px(px(6.))
                    .cursor_pointer()
                    .rounded(px(6.))
                    .hover(|s| s.bg(rgb(0x087aff)).text_color(rgb(0xffffff)))
                    .child(div().w(px(14.)).child(if selected == i { "✓" } else { "" }))
                    .child(label(name))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        match self {
                            Self::Axis => v.step_mut().options.axis = AXES[i],
                            Self::Show => v.show = PLACES[i],
                        }
                        v.menu = None;
                        cx.stop_propagation();
                        cx.notify()
                    }))
            }));
        target("quick-dismiss")
            .absolute()
            .inset_0()
            .occlude()
            .on_click(cx.listener(|v, _, _, cx| {
                v.menu = None;
                cx.notify()
            }))
            .child(options)
    }
}

fn group() -> Div {
    card().py(px(0.)).px(px(14.)).gap(px(0.)).rounded(px(14.))
}
fn divider() -> Div {
    div().h(px(1.)).flex_none().bg(rgba(0x88889036))
}
fn link(key: &'static str) -> Stateful<Div> {
    target(key)
        .debug_selector(move || key.into())
        .aria_label(tr(key))
        .cursor_pointer()
        .text_color(rgb(0x087aff))
        .hover(|s| s.opacity(0.75))
}

impl Panel {
    fn issue(&self) -> Option<&'static str> {
        self.plan
            .preview()
            .first()
            .and_then(|r| r.as_ref().err())
            .copied()
    }
    pub(super) fn quick_height(&self) -> f32 {
        let mut h = 430.;
        if self.more {
            h += 52.;
            if self.visible_fields().contains(&Field::Quality) {
                h += 40.
            }
        }
        if self.issue().is_some() {
            h += 24.
        }
        h
    }

    fn quick_header(&self, dark: bool, cx: &Context<Self>) -> Div {
        let n = self.step().inputs.len();
        let count = if n == 1 {
            tr("quick-image")
        } else {
            counted("quick-images", n)
        };
        let subtitle = row()
            .text_size(px(12.))
            .child(div().opacity(0.7).child(count))
            .child("·")
            .child(
                link("quick-change")
                    .child(tr("quick-change"))
                    .on_click(cx.listener(|v, _, _, cx| v.go(Screen::Pick, cx))),
            );
        let apply = button("quick-apply", "quick-apply", ButtonStyle::Primary)
            .flex_none()
            .h(px(44.))
            .px(px(if self.compact { 12. } else { 16. }))
            .text_size(px(14.))
            .when(self.valid(), |s| {
                s.on_click(cx.listener(|v, _, w, cx| v.start(false, w, cx)))
            })
            .when(!self.valid(), |s| s.opacity(0.45).cursor_default());
        row()
            .flex_none()
            .h(px(54.))
            .gap(px(11.))
            .child(form::back_button(Self::back, dark, cx))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(
                        div()
                            .text_size(px(17.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(rtl(), |s| s.text_right())
                            .child(tr(self.step().tool.label())),
                    )
                    .child(subtitle),
            )
            .child(apply)
    }

    pub(super) fn quick(&self, w: &Window, cx: &Context<Self>) -> Div {
        let dark = form::dark(w);
        let size = group()
            .child(Menu::Axis.control(self, cx))
            .child(divider())
            .child(
                row()
                    .h(px(50.))
                    .gap(px(8.))
                    .child(label(tr("quick-size")))
                    .child(
                        div().flex().w(px(96.)).child(
                            self.input("quick-size", Field::Pixels, cx)
                                .h(px(40.))
                                .px(px(18.))
                                .bg(rgb(if dark { 0x252527 } else { 0xffffff })),
                        ),
                    )
                    .child(div().text_size(px(12.)).opacity(0.72).child("px")),
            );
        let delivery = group()
            .mt(px(16.))
            .child(Menu::Show.control(self, cx))
            .child(divider())
            .child(
                toggle("quick-copy", self.copy, cx, |v, cx| {
                    v.copy = !v.copy;
                    cx.notify()
                })
                .h(px(38.)),
            );
        let more = link("quick-more")
            .mt(px(11.))
            .h(px(24.))
            .flex()
            .items_center()
            .gap(px(5.))
            .when(rtl(), |s| s.flex_row_reverse())
            .text_color(rgb(if dark { 0xcccccf } else { 0x67676d }))
            .text_size(px(13.))
            .child(div().text_size(px(10.)).child(if self.more {
                "▼"
            } else if rtl() {
                "◀"
            } else {
                "▶"
            }))
            .child(tr("quick-more"))
            .on_click(cx.listener(|v, _, _, cx| {
                v.more = !v.more;
                v.field = None;
                cx.notify()
            }));
        let body = div()
            .id("quick-controls")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(size)
            .child(
                small(tr("quick-ratio"))
                    .mt(px(10.))
                    .text_size(px(12.))
                    .line_height(px(18.)),
            )
            .child(delivery)
            .child(more)
            .when(self.more, |b| {
                b.child(
                    group()
                        .mt(px(10.))
                        .child(
                            toggle("flow-upscale", self.step().options.upscale, cx, |v, cx| {
                                v.step_mut().options.upscale ^= true;
                                cx.notify()
                            })
                            .h(px(42.)),
                        )
                        .when(self.visible_fields().contains(&Field::Quality), |g| {
                            g.child(divider()).child(
                                self.field_row("flow-quality", Field::Quality, cx)
                                    .h(px(39.)),
                            )
                        }),
                )
            })
            .when_some(self.issue(), |b, e| b.child(controls::error(e).mt(px(6.))));
        let add = link("quick-add")
            .mt(px(12.))
            .h(px(25.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .when(rtl(), |s| s.flex_row_reverse())
            .text_size(px(13.))
            .child(div().text_size(px(19.)).child("+"))
            .child(tr("quick-add"))
            .on_click(cx.listener(|v, _, _, cx| v.go(Screen::Tools, cx)));
        form::inline(&self.focus, dark)
            .relative()
            .gap(px(0.))
            .p(px(19.))
            .text_size(px(14.))
            .on_key_down(cx.listener(Self::key))
            .child(self.quick_header(dark, cx).mb(px(20.)))
            .child(body)
            .child(divider())
            .child(add)
            .when_some(self.menu, |s, menu| s.child(menu.popup(self, dark, cx)))
    }
}
