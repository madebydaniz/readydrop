use super::*;
use crate::{
    i18n::counted,
    ui::components::form::{divider, field_row, section},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Show {
    Current,
    New,
    Manager,
}

const AXES: [(Axis, &str); 3] = [
    (Axis::Long, "quick-long"),
    (Axis::Width, "flow-width"),
    (Axis::Height, "flow-height"),
];
const PLACES: [(Show, &str); 3] = [
    (Show::Current, "quick-current"),
    (Show::New, "quick-new"),
    (
        Show::Manager,
        if cfg!(target_os = "macos") {
            "quick-finder"
        } else if cfg!(windows) {
            "quick-explorer"
        } else {
            "quick-manager"
        },
    ),
];

impl Panel {
    fn issue(&self) -> Option<&'static str> {
        self.plan
            .preview()
            .first()
            .and_then(|r| r.as_ref().err())
            .copied()
    }

    pub(super) fn quick_height(&self) -> f32 {
        let mut h = 356.;
        if self.more {
            h += 54.;
            if self.visible_fields().contains(&Field::Quality) {
                h += 41.;
            }
        }
        if self.issue().is_some() {
            h += 28.;
        }
        h
    }

    pub(super) fn quick(&self, w: &Window, cx: &Context<Self>) -> Div {
        let dark = form::dark(w);
        let scanning = self.screen == Screen::Scan;
        let subtitle = if scanning {
            small(tr(if self.selected {
                "flow-selection"
            } else {
                "flow-originals"
            }))
            .into_any_element()
        } else {
            let count = match self.step().inputs.len() {
                1 => tr("quick-image"),
                n => counted("quick-images", n),
            };
            form::subtitle_action(count, "quick-change", cx, |v, cx| v.go(Screen::Pick, cx))
                .into_any_element()
        };
        let submit = form::submit(
            "quick-apply",
            "quick-apply",
            if scanning {
                form::ButtonState::Loading
            } else {
                self.valid().into()
            },
            cx,
            |v, w, cx| v.start(false, w, cx),
        );
        let root = self
            .pickers
            .scope(form::inline(&self.focus, dark))
            .on_key_down(cx.listener(Self::key))
            .child(form::header(
                subtitle,
                Self::back,
                Resize.label(),
                submit,
                dark,
                cx,
            ));
        if scanning {
            return root.child(form::loading("flow-scan"));
        }

        let axis = self.pickers.field(
            "quick-axis",
            self.step().options.axis,
            &AXES,
            cx,
            Self::set_axis,
        );
        let show = self
            .pickers
            .field("quick-show", self.show, &PLACES, cx, Self::set_show);
        let size = section()
            .child(field_row("quick-axis").child(axis))
            .child(divider())
            .child(
                field_row("quick-size").child(
                    row()
                        .w(px(100.))
                        .child(self.input("quick-size", Field::Pixels, cx))
                        .child(small("px")),
                ),
            );
        let delivery = section()
            .child(field_row("quick-show").child(show))
            .child(divider())
            .child(form::toggle_row("quick-copy", self.copy, cx, |v, cx| {
                v.copy = !v.copy;
                cx.notify()
            }));
        let body = form::stack()
            .child(size)
            .child(form::hint(tr("quick-ratio")))
            .child(delivery)
            .child(row().child(action("quick-more", self.more, cx, |v, _, cx| {
                v.more = !v.more;
                v.field = None;
                cx.notify()
            })))
            .when(self.more, |b| {
                b.child(
                    section()
                        .child(form::toggle_row(
                            "flow-upscale",
                            self.step().options.upscale,
                            cx,
                            |v, cx| {
                                v.step_mut().options.upscale ^= true;
                                cx.notify()
                            },
                        ))
                        .when(self.visible_fields().contains(&Field::Quality), |section| {
                            section
                                .child(divider())
                                .child(field_row("flow-quality").child(
                                    row().w(px(100.)).child(self.input(
                                        "flow-quality",
                                        Field::Quality,
                                        cx,
                                    )),
                                ))
                        }),
                )
            })
            .when_some(self.issue(), |b, e| b.child(form::validation(tr(e))));
        root.child(form::scroll("quick-controls", &self.scroll).child(body))
            .child(row().child(action("quick-add", false, cx, |v, _, cx| {
                v.go(Screen::Tools, cx)
            })))
    }

    pub(super) fn set_axis(&mut self, axis: Axis) {
        self.step_mut().options.axis = axis;
    }
    pub(super) fn set_show(&mut self, show: Show) {
        self.show = show;
    }
}
