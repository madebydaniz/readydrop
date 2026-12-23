use super::{Activation, Preferences, Sheet, divider, group, pill, row, setting};
use crate::{
    Sort,
    i18n::{rtl, tr},
    macos::{activation, login},
    settings::interaction::{BorderClick, FileClick},
    ui,
};
use gpui::{Context, Div, FontWeight, div, prelude::*, px};

const CLICK: &str = "M11 3v3M5 5l2 2M3 11h3M5 17l2-2M17 5l-2 2M10 10l10 4-4 2-2 4z";
const STAR: &str = "M12 2l3 7 7 1-5 5 1 7-6-4-6 4 1-7-5-5 7-1z";
use super::LANGUAGES;

fn sheet_body(title: &'static str, content: Div) -> Div {
    div().child(
        div()
            .id("options-scroll")
            .max_h(px(500.))
            .overflow_y_scroll()
            .p(px(20.))
            .child(
                div()
                    .mb(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .when(rtl(), |s| s.text_right())
                    .child(tr(title)),
            )
            .child(content),
    )
}

impl Preferences {
    pub(super) fn interactions(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = &cx.global::<Activation>().interaction;
        let file = self.preference(
            "file-click",
            prefs.file,
            &[
                (FileClick::Reveal, "reveal"),
                (FileClick::Open, "open-files"),
                (FileClick::Preview, "quick-look"),
                (FileClick::None, "no-action"),
            ],
            |p, v| p.interaction.file = v,
        );
        let edge = self.preference(
            "border-click",
            prefs.border,
            &[
                (BorderClick::Edge, "snap-edge"),
                (BorderClick::Corner, "move-corner"),
                (BorderClick::None, "no-action"),
            ],
            |p, v| p.interaction.border = v,
        );
        let sort = self.preference("default-sort", prefs.sort, &Sort::OPTIONS, |p, v| {
            p.interaction.sort = v
        });
        let actions = pill("edit-actions", "edit").on_click(cx.listener(|this, _, _, cx| {
            this.sheet = Some(Sheet::Actions);
            cx.notify();
        }));
        let advanced = pill("advanced", "advanced").on_click(cx.listener(|this, _, _, cx| {
            this.sheet = Some(Sheet::Advanced);
            cx.notify();
        }));
        let smart = Self::toggle_preference(
            "smart-names",
            prefs.smart_names,
            |p, v| p.interaction.smart_names = v,
            cx,
        );
        let align =
            Self::toggle_preference("align", prefs.align, |p, v| p.interaction.align = v, cx);
        let aside = Self::toggle_preference(
            "move-aside",
            prefs.move_aside,
            |p, v| p.interaction.move_aside = v,
            cx,
        );
        div()
            .child(
                group(dark)
                    .child(setting(CLICK, "file-click", None, file))
                    .child(divider().child(setting(
                        "M2 5h20v14H2zM13 16v-6l6 3-3 1 2 4",
                        "border-click",
                        None,
                        edge,
                    ))),
            )
            .child(group(dark).child(setting(
                STAR,
                "customize-actions",
                Some("actions-help"),
                actions,
            )))
            .child(
                group(dark)
                    .child(setting(
                        "M6 4v16M2 8l4-4 4 4M18 20V4m-4 12 4 4 4-4",
                        "default-sort",
                        None,
                        super::info(sort, "manual-first", cx),
                    ))
                    .child(divider().child(setting(
                        "M11 3q0 9 9 9-9 0-9 9 0-9-9-9 9 0 9-9M19 3v5m-2-3h5",
                        "smart-names",
                        None,
                        super::info(smart, "smart-help", cx),
                    )))
                    .child(divider().child(setting(
                        "M2 5h8v14H2zM14 5h8v14h-8z",
                        "align",
                        None,
                        super::info(align, "align-help", cx),
                    )))
                    .child(divider().child(setting(
                        "M3 4h18v16H3zM6 12h10m-4-4 4 4-4 4M18 7v10",
                        "move-aside",
                        None,
                        super::info(aside, "aside-help", cx),
                    ))),
            )
            .child(row().justify_end().child(advanced))
    }

    pub(super) fn actions(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = &cx.global::<Activation>().interaction;
        let mut group = group(dark);
        for (index, (action, key)) in crate::shelf::window::menu::file_menu()
            .into_iter()
            .enumerate()
        {
            let option = self.preference(
                key,
                prefs.in_submenu(key),
                &[(false, "main-menu"), (true, "sub-menu")],
                move |p, v| {
                    p.interaction.submenu.insert(key.to_owned(), v);
                },
            );
            group = group.when(index > 0, |s| s.child(divider())).child(setting(
                action.icon_path(),
                key,
                None,
                option,
            ));
        }
        sheet_body("customize-actions", group)
    }

    pub(super) fn advanced(dark: bool, cx: &Context<Self>) -> Div {
        let prefs = &cx.global::<Activation>().interaction;
        let color = Self::toggle_preference(
            "auto-color",
            prefs.auto_color,
            |p, v| p.interaction.auto_color = v,
            cx,
        );
        let collapse = Self::toggle_preference(
            "blur-collapse",
            prefs.collapse,
            |p, v| p.interaction.collapse = v,
            cx,
        );
        let space = Self::toggle_preference(
            "keep-space",
            prefs.own_space,
            |p, v| p.interaction.own_space = v,
            cx,
        );
        const PALETTE: &str =
            "M2 12a10 10 0 1 1 20 0q0 3-4 3h-3q-2 0-1 3t-3 3Q2 21 2 12M6 11h1m2-4h1m4 0h1m2 4h1";
        const SPACE: &str = "M2 4h8v7H2zM2 15h8v5H2zM14 6h8v12h-8z";
        let group = group(dark)
            .child(setting(PALETTE, "auto-color", Some("manual-first"), color))
            .child(divider().child(setting(ui::STACK, "blur-collapse", None, collapse)))
            .child(divider().child(setting(SPACE, "keep-space", Some("manual-first"), space)));
        sheet_body("interactions", group)
    }

    pub(super) fn general(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = cx.global::<Activation>();
        let tag = LANGUAGES
            .iter()
            .find(|(tag, _)| *tag == prefs.language)
            .map_or("", |x| x.0);
        let language = self.preference("language", tag, LANGUAGES, |p, v| p.language = v.into());
        let manage = pill("manage", "manage").on_click(cx.listener(|this, _, _, cx| {
            this.measure(cx);
            this.sheet = Some(Sheet::Data);
            cx.notify();
        }));
        const LOGIN: &str = "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M9 9a3 3 0 1 0 6 0a3 3 0 1 0-6 0M5 19q7-11 14 0";
        const LANGUAGE: &str =
            "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M2 12h20M12 2q-9 10 0 20 9-10 0-20";
        let general = group(dark).when_some(self.login, |s, enabled| {
            let toggle = ui::components::form::switch(
                "launch-login",
                enabled,
                ui::components::form::SwitchStyle::Preference,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Err(message) = login::set(!enabled) {
                    activation::alert(cx, "launch-login", message);
                }
                this.login = login::enabled();
                cx.notify();
            }));
            s.child(setting(LOGIN, "launch-login", None, toggle))
                .child(divider())
        });
        div()
            .child(general.child(setting(LANGUAGE, "language", None, language)))
            .child(group(dark).child(setting(ui::SLIDERS, "app-data", None, manage)))
    }

    pub(super) fn data(&self, dark: bool, cx: &Context<Self>) -> Div {
        sheet_body("app-data", self.storage(dark, cx))
    }
}
