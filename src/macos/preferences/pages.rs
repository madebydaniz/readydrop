use super::{Activation, Preferences, Sheet, divider, picker, pill, row, setting, target};
use crate::{
    HISTORY, SLIDERS, STACK, Sort, file_size, history,
    i18n::{rtl, tr},
    icon,
    macos::{
        activation,
        interaction::{BorderClick, FileClick},
        login,
    },
};
use gpui::{Context, Div, FontWeight, PromptLevel, Window, div, prelude::*, px, rgb};

const CLICK: &str = "M11 3v3M5 5l2 2M3 11h3M5 17l2-2M17 5l-2 2M10 10l10 4-4 2-2 4z";
const STAR: &str = "M12 2l3 7 7 1-5 5 1 7-6-4-6 4 1-7-5-5 7-1z";
const LANGUAGES: &[(&str, &str)] = &[
    ("", "system-language"),
    ("ar", "@العربية"),
    ("bn", "@বাংলা"),
    ("cs", "@Čeština"),
    ("da", "@Dansk"),
    ("de", "@Deutsch"),
    ("el", "@Ελληνικά"),
    ("en", "@English"),
    ("es", "@Español"),
    ("fa", "@فارسی"),
    ("fi", "@Suomi"),
    ("fr", "@Français"),
    ("he", "@עברית"),
    ("hi", "@हिन्दी"),
    ("hu", "@Magyar"),
    ("id", "@Bahasa Indonesia"),
    ("it", "@Italiano"),
    ("ja", "@日本語"),
    ("ko", "@한국어"),
    ("ms", "@Bahasa Melayu"),
    ("nb", "@Norsk bokmål"),
    ("nl", "@Nederlands"),
    ("pl", "@Polski"),
    ("pt", "@Português (Brasil)"),
    ("pt-PT", "@Português (Portugal)"),
    ("ro", "@Română"),
    ("ru", "@Русский"),
    ("sv", "@Svenska"),
    ("th", "@ไทย"),
    ("tr", "@Türkçe"),
    ("uk", "@Українська"),
    ("ur", "@اردو"),
    ("vi", "@Tiếng Việt"),
    ("zh", "@简体中文"),
    ("zh-TW", "@繁體中文"),
];

struct Hint(&'static str);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(10.))
            .shadow_md()
            .p(px(10.))
            .max_w(px(255.))
            .bg(rgb(0x323236))
            .text_color(rgb(0xffffff))
            .text_size(px(12.))
            .line_height(px(17.))
            .when(rtl(), |s| s.text_right())
            .child(tr(self.0))
    }
}

fn info(control: impl IntoElement, key: &'static str) -> Div {
    row().gap(px(8.)).child(control).child(
        target(key)
            .aria_label(tr(key))
            .cursor_pointer()
            .child(icon(
                "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M12 7v1m-2 3h2v6m-2 0h4",
                14.,
                0x87878b,
            ))
            .tooltip(move |_, cx| cx.new(|_| Hint(key)).into()),
    )
}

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
        let file = picker(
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
        let edge = picker(
            "border-click",
            prefs.border,
            &[
                (BorderClick::Edge, "snap-edge"),
                (BorderClick::Corner, "move-corner"),
                (BorderClick::None, "no-action"),
            ],
            |p, v| p.interaction.border = v,
        );
        let sort = picker("default-sort", prefs.sort, &Sort::OPTIONS, |p, v| {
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
        let smart = Self::toggle(
            "smart-names",
            prefs.smart_names,
            |p, v| p.interaction.smart_names = v,
            cx,
        );
        let align = Self::toggle("align", prefs.align, |p, v| p.interaction.align = v, cx);
        let aside = Self::toggle(
            "move-aside",
            prefs.move_aside,
            |p, v| p.interaction.move_aside = v,
            cx,
        );
        div()
            .child(
                Self::group(dark)
                    .child(setting(CLICK, "file-click", None, file))
                    .child(divider().child(setting(
                        "M2 5h20v14H2zM13 16v-6l6 3-3 1 2 4",
                        "border-click",
                        None,
                        edge,
                    ))),
            )
            .child(Self::group(dark).child(setting(
                STAR,
                "customize-actions",
                Some("actions-help"),
                actions,
            )))
            .child(
                Self::group(dark)
                    .child(setting(
                        "M6 4v16M2 8l4-4 4 4M18 20V4m-4 12 4 4 4-4",
                        "default-sort",
                        None,
                        info(sort, "new-only"),
                    ))
                    .child(divider().child(setting(
                        "M11 3q0 9 9 9-9 0-9 9 0-9-9-9 9 0 9-9M19 3v5m-2-3h5",
                        "smart-names",
                        None,
                        info(smart, "smart-help"),
                    )))
                    .child(divider().child(setting(
                        "M2 5h8v14H2zM14 5h8v14h-8z",
                        "align",
                        None,
                        info(align, "align-help"),
                    )))
                    .child(divider().child(setting(
                        "M3 4h18v16H3zM6 12h10m-4-4 4 4-4 4M18 7v10",
                        "move-aside",
                        None,
                        info(aside, "aside-help"),
                    ))),
            )
            .child(row().justify_end().child(advanced))
    }

    pub(super) fn actions(dark: bool, cx: &Context<Self>) -> Div {
        let prefs = &cx.global::<Activation>().interaction;
        let mut group = Self::group(dark);
        for (index, (action, key)) in super::menu::file_menu().into_iter().enumerate() {
            let option = picker(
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
        let color = Self::toggle(
            "auto-color",
            prefs.auto_color,
            |p, v| p.interaction.auto_color = v,
            cx,
        );
        let collapse = Self::toggle(
            "blur-collapse",
            prefs.collapse,
            |p, v| p.interaction.collapse = v,
            cx,
        );
        let space = Self::toggle(
            "keep-space",
            prefs.own_space,
            |p, v| p.interaction.own_space = v,
            cx,
        );
        sheet_body("interactions",Self::group(dark)
            .child(setting("M2 12a10 10 0 1 1 20 0q0 3-4 3h-3q-2 0-1 3t-3 3Q2 21 2 12M6 11h1m2-4h1m4 0h1m2 4h1","auto-color",Some("new-only"),color))
            .child(divider().child(setting(STACK,"blur-collapse",None,collapse)))
            .child(divider().child(setting("M2 4h8v7H2zM2 15h8v5H2zM14 6h8v12h-8z","keep-space",Some("new-only"),space))))
    }

    pub(super) fn general(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = cx.global::<Activation>();
        let tag = LANGUAGES
            .iter()
            .find(|(tag, _)| *tag == prefs.language)
            .map_or("", |x| x.0);
        let language = picker("language", tag, LANGUAGES, |p, v| p.language = v.into());
        let manage = pill("manage", "manage").on_click(cx.listener(|this, _, _, cx| {
            this.sheet = Some(Sheet::Data);
            cx.notify();
        }));
        const LOGIN: &str = "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M9 9a3 3 0 1 0 6 0a3 3 0 1 0-6 0M5 19q7-11 14 0";
        const LANGUAGE: &str =
            "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M2 12h20M12 2q-9 10 0 20 9-10 0-20";
        let group = Self::group(dark).when_some(self.login, |s, enabled| {
            let toggle = Self::switch("launch-login", enabled).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Err(message) = login::set(!enabled) {
                        activation::alert(cx, "launch-login", message);
                    }
                    this.login = login::enabled();
                    cx.notify();
                },
            ));
            s.child(setting(LOGIN, "launch-login", None, toggle))
                .child(divider())
        });
        div()
            .child(group.child(setting(
                LANGUAGE,
                "language",
                Some("restart-language"),
                language,
            )))
            .child(Self::group(dark).child(setting(SLIDERS, "app-data", None, manage)))
    }

    pub(super) fn data(dark: bool, cx: &Context<Self>) -> Div {
        let file = history::file(cx);
        let count = history::entries(cx).len();
        let size = file
            .and_then(|path| path.metadata().ok())
            .map(|m| file_size(m.len()))
            .unwrap_or_default();
        let buttons = row()
            .gap(px(8.))
            .flex_wrap()
            .when_some(file, |s, path| {
                let path = path.to_owned();
                s.child(pill("show-data", "reveal").on_click(move |_, _, cx| {
                    if path.exists() {
                        cx.reveal_path(&path);
                    } else if let Some(dir) = path.parent() {
                        cx.open_with_system(dir);
                    }
                }))
            })
            .when(count > 0, |s| {
                s.child(pill("clear-data", "clear-history").on_click(cx.listener(
                    |_, _, window, cx| {
                        let answer = window.prompt(
                            PromptLevel::Warning,
                            &tr("clear-history"),
                            Some(&tr("clear-help")),
                            &[tr("cancel").as_str(), tr("clear-history").as_str()],
                            cx,
                        );
                        cx.spawn(async move |this, cx| {
                            if matches!(answer.await, Ok(1)) {
                                let _ = this.update(cx, |_, cx| {
                                    history::clear(cx);
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    },
                )))
            });
        sheet_body(
            "app-data",
            div()
                .child(
                    Self::group(dark).child(setting(
                        HISTORY,
                        "recent-shelves",
                        Some("clear-help"),
                        row()
                            .gap(px(10.))
                            .child(count.to_string())
                            .child(div().opacity(0.65).child(size)),
                    )),
                )
                .child(buttons),
        )
    }
}
