use super::*;
use crate::{i18n::rtl, shelf::file_size, target};
use gpui::{Div, FontWeight, Stateful, WindowAppearance, div, rgb, rgba};

pub(super) fn row() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .when(rtl(), |s| s.flex_row_reverse())
}
pub(super) fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(9.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(rgba(0x88889013))
}
pub(super) fn label(text: impl Into<String>) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
pub(super) fn ltr(text: String) -> String {
    if rtl() {
        format!("\u{2066}{text}\u{2069}")
    } else {
        text
    }
}

pub(super) fn small(text: impl Into<String>) -> Div {
    div()
        .text_size(px(11.5))
        .line_height(px(16.))
        .opacity(0.75)
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
pub(super) fn hint(text: String) -> gpui::AnyElement {
    if !rtl() {
        return small(text).into_any_element();
    }
    div()
        .text_size(px(11.5))
        .line_height(px(16.))
        .opacity(0.75)
        .id(gpui::SharedString::from(text.clone()))
        .aria_label(text.clone())
        .child(paragraph::Paragraph(text))
        .into_any_element()
}
pub(super) fn button(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    active: bool,
) -> Stateful<Div> {
    let title = if matches!(key, "ZIP" | "7z" | "×" | "+" | "‹" | "›") {
        key.into()
    } else {
        tr(key)
    };
    target(id)
        .debug_selector(move || key.to_owned())
        .aria_label(title.clone())
        .cursor_pointer()
        .flex()
        .justify_center()
        .items_center()
        .rounded_full()
        .min_h(px(25.))
        .px(px(10.))
        .text_size(px(12.))
        .when(active, |s| {
            let (base, hover) = match key {
                "trash-confirm" => (0xd73530, 0xb72d28),
                _ => (0x087aff, 0x006be2),
            };
            s.bg(rgb(base))
                .text_color(rgb(0xffffff))
                .hover(|s| s.bg(rgb(hover)))
        })
        .when(!active, |s| {
            s.bg(rgba(0x88888826)).hover(|s| s.bg(rgba(0x88888847)))
        })
        .child(title)
}
pub(super) fn action(
    key: &'static str,
    active: bool,
    cx: &Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window, &mut Context<Panel>) + 'static,
) -> Stateful<Div> {
    button(key, key, active).on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
pub(super) fn toggle(
    key: &'static str,
    checked: bool,
    cx: &Context<Panel>,
    f: impl Fn(&mut Panel, &mut Context<Panel>) + 'static,
) -> Div {
    row().child(label(tr(key))).child(
        target(key)
            .debug_selector(move || key.to_owned())
            .aria_label(tr(key))
            .w(px(36.))
            .h(px(17.))
            .flex()
            .items_center()
            .px(px(2.))
            .when(checked != rtl(), |s| s.justify_end())
            .cursor_pointer()
            .rounded_full()
            .bg(if checked {
                rgb(0x087aff)
            } else {
                rgba(0x88888855)
            })
            .child(
                div()
                    .rounded_full()
                    .h(px(13.))
                    .w(px(20.))
                    .bg(rgb(0xffffff))
                    .shadow_sm(),
            )
            .on_click(cx.listener(move |s, _, _, cx| f(s, cx))),
    )
}

impl Panel {
    fn group(&self, title: &'static str, group: Group, cx: &Context<Self>) -> Div {
        if self.mode != Mode::Shelf {
            return row().flex_wrap().child(label(tr(title)).min_w(px(95.)));
        }
        let header = row().child(label(tr(title)));
        let custom = self.shelf.custom(group);
        let source = if custom {
            "arc-custom"
        } else {
            "arc-inherited"
        };
        let mut header = header.child(small(tr(source)));
        if custom {
            header = header.child(
                button(("reset", group as usize), "arc-reset-group", false).on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.shelf.reset(group);
                        if matches!(group, Group::Exclusions) {
                            s.clear_rule_draft();
                        }
                        s.save_shelf(cx);
                        cx.notify();
                    },
                )),
            );
        } else if matches!(group, Group::Exclusions) {
            header = header.child(action("arc-custom", false, cx, |s, _, cx| {
                s.set_rules(s.options(cx).exclusions, cx)
            }));
        }
        row().flex_wrap().child(header.w_full())
    }

    fn password_fields(&self, cx: &Context<Self>) -> Div {
        let (key, path) = if self.form.visible {
            (
                "arc-hide",
                "M3 3l18 18M9 5.5Q17 3 22 12q-1 2-3 4M6 7Q3 9 2 12q5 9 15 6M9 10a3 3 0 0 0 5 5",
            )
        } else {
            (
                "arc-show",
                "M2 12Q12 -2 22 12Q12 26 2 12ZM9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
            )
        };
        let visibility = target("arc-visibility")
            .debug_selector(move || key.to_owned())
            .aria_label(tr(key))
            .flex_none()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0x88888826)))
            .active(|s| s.bg(rgba(0x88888847)))
            .child(crate::icon(path, 18., 0x1675e5))
            .on_click(cx.listener(|s, _, _, cx| {
                s.form.visible = !s.form.visible;
                cx.notify();
            }));
        row()
            .child(self.input("arc-password", Field::Password, cx))
            .child(self.input("arc-confirm", Field::Confirm, cx))
            .child(visibility)
    }

    fn controls(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let format = self.group("arc-format", Group::Format, cx).children(
            [(Format::Zip, "ZIP"), (Format::SevenZip, "7z")].map(|(v, key)| {
                action(key, opt.format == v, cx, move |s, _, cx| {
                    s.change(
                        Overrides {
                            format: Some(v),
                            ..Default::default()
                        },
                        cx,
                    )
                })
            }),
        );
        let levels = self
            .group("arc-level", Group::Compression, cx)
            .flex_wrap()
            .children(
                [
                    (Compression::Store, "arc-store"),
                    (Compression::Fast, "arc-fast"),
                    (Compression::Balanced, "arc-balanced"),
                    (Compression::Maximum, "arc-max"),
                ]
                .map(|(v, key)| {
                    action(key, opt.compression == v, cx, move |s, _, cx| {
                        s.change(
                            Overrides {
                                compression: Some(v),
                                ..Default::default()
                            },
                            cx,
                        )
                    })
                }),
            );
        let controls = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(10.))
            .child(card().child(format).child(levels));
        let mut password = card();
        if self.mode != Mode::Create {
            password = password.child(
                self.group("arc-password", Group::Password, cx)
                    .children(self.protection_choices(opt, cx)),
            );
        } else if opt.protection == Protection::Off {
            return controls;
        }
        if opt.protection != Protection::Off {
            if opt.format == Format::SevenZip {
                password = password.child(toggle("arc-names", opt.encrypt_names, cx, |s, cx| {
                    s.change(
                        Overrides {
                            encrypt_names: Some(!s.options(cx).encrypt_names),
                            ..Default::default()
                        },
                        cx,
                    )
                }));
            }
            password = password.child(hint(tr(if opt.format == Format::Zip {
                "arc-zip-hint"
            } else {
                "arc-7z-hint"
            })));
        }
        let vault = self.mode == Mode::App && opt.protection == Protection::Saved;
        if vault {
            password = password.child(if self.vault_busy {
                row().child(tr("arc-preparing"))
            } else {
                row()
                    .flex_wrap()
                    .child(action("arc-change", false, cx, |s, w, cx| {
                        s.form = Form {
                            editing: true,
                            ..Default::default()
                        };
                        s.field = Some(Field::Password);
                        w.focus(&s.focus, cx);
                        cx.notify();
                    }))
                    .child(action("arc-delete", false, cx, |s, _, cx| {
                        s.vault(true, cx)
                    }))
            });
        }
        if vault && self.form.editing {
            password = password
                .child(self.password_fields(cx))
                .child(row().justify_end().child(action(
                    "arc-save-secret",
                    true,
                    cx,
                    |s, _, cx| s.vault(false, cx),
                )));
        }
        controls.child(password)
    }

    fn protection_choices(&self, opt: &Options, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let create = self.mode == Mode::Create;
        let saved = !create
            || opt.protection == Protection::Saved
            || self.shelf.protection == Some(Protection::Saved)
            || cx
                .try_global::<Defaults>()
                .is_some_and(|d| d.options.protection == Protection::Saved);
        [
            (Protection::Off, "arc-off"),
            (
                Protection::Ask,
                if create { "arc-manual" } else { "arc-ask" },
            ),
            (
                Protection::Saved,
                if create {
                    "arc-use-default"
                } else {
                    "arc-default"
                },
            ),
        ]
        .into_iter()
        .filter(|(mode, _)| saved || *mode != Protection::Saved)
        .map(|(mode, key)| {
            action(key, opt.protection == mode, cx, move |s, w, cx| {
                if s.options(cx).protection != mode {
                    s.change(
                        Overrides {
                            protection: Some(mode),
                            ..Default::default()
                        },
                        cx,
                    );
                }
                if create && mode == Protection::Ask {
                    s.focus_field(Field::Password, w, cx);
                }
            })
        })
        .collect()
    }

    fn rule_tag(&self, i: usize, rule: &Rule, cx: &Context<Self>) -> Div {
        let enabled = rule.enabled;
        let editing = self.edit_rule.as_ref() == Some(&rule.pattern);
        let name = ltr(rule.pattern.clone());
        let toggle_key = if enabled {
            "arc-disable-rule"
        } else {
            "arc-enable-rule"
        };
        let control = |action: &'static str, key: &str| {
            target((action, i))
                .debug_selector(move || format!("arc-{action}-{i}"))
                .aria_label(format!("{} {name}", tr(key)))
                .flex()
                .items_center()
                .justify_center()
                .size(px(21.))
                .cursor_pointer()
                .rounded_full()
                .hover(|s| s.bg(rgba(0x88888835)))
        };
        let check = control("toggle", toggle_key)
            .child(
                div()
                    .size(px(14.))
                    .rounded_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .when(enabled, |s| {
                        s.bg(rgb(0x087aff))
                            .text_color(rgb(0xffffff))
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .child("✓")
                    })
                    .when(!enabled, |s| s.border_1().border_color(rgba(0x88888899))),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                let mut list = s.options(cx).exclusions;
                if let Some(item) = list.rules.get_mut(i) {
                    item.enabled = !item.enabled;
                    s.set_rules(list, cx);
                }
            }));
        let remove = control("remove", "arc-remove-rule")
            .child("×")
            .on_click(cx.listener(move |s, _, _, cx| {
                let mut list = s.options(cx).exclusions;
                if i < list.rules.len() {
                    let removed = list.rules.remove(i);
                    if s.edit_rule.as_ref() == Some(&removed.pattern) {
                        s.clear_rule_draft();
                    }
                    s.set_rules(list, cx);
                }
            }));
        let edit = target(("edit", i))
            .debug_selector(move || format!("arc-edit-{i}"))
            .aria_label(format!("{} {name}", tr("arc-edit")))
            .cursor_pointer()
            .max_w(px(280.))
            .truncate()
            .text_ellipsis_middle()
            .when(!enabled, |s| s.opacity(0.6).line_through())
            .hover(|s| s.text_color(rgb(0x087aff)))
            .child(name)
            .on_click(cx.listener(move |s, _, w, cx| {
                if let Some(item) = s.options(cx).exclusions.rules.get(i) {
                    s.edit_rule = Some(item.pattern.clone());
                    s.pattern = item.pattern.clone().into();
                    s.error = None;
                    s.focus_field(Field::Pattern, w, cx);
                }
            }));
        row()
            .gap(px(3.))
            .px(px(3.))
            .py(px(2.))
            .rounded_full()
            .text_size(px(12.))
            .bg(rgba(if enabled { 0x087aff1a } else { 0x8888881f }))
            .border_1()
            .border_color(rgba(if editing { 0x087affff } else { 0x00000000 }))
            .child(check)
            .child(edit)
            .child(remove)
    }

    fn rules(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let rules = &opt.exclusions;
        let mut title = self.group("arc-rules", Group::Exclusions, cx);
        if self.mode == Mode::App {
            title = title.child(action("arc-reset-rules", false, cx, |s, _, cx| {
                s.clear_rule_draft();
                s.set_rules(Exclusions::default(), cx);
            }));
        }
        let mut content = card().child(title).child(hint(tr("arc-globs")));
        content = content.child(
            row()
                .child(self.input("arc-pattern", Field::Pattern, cx))
                .child(action(
                    if self.edit_rule.is_some() {
                        "arc-apply"
                    } else {
                        "arc-add"
                    },
                    false,
                    cx,
                    |s, _, cx| s.apply_rule(cx),
                ))
                .when(!self.pattern.is_empty() || self.edit_rule.is_some(), |el| {
                    el.child(action("×", false, cx, |s, _, cx| {
                        s.clear_rule_draft();
                        cx.notify();
                    }))
                }),
        );
        if !self.pattern.is_empty()
            && let Err(e) = plan::validate(self.pattern.trim())
        {
            content = content.child(small(e).text_color(rgb(0xd94a3b)));
        }
        content.when(!rules.rules.is_empty(), |s| {
            s.child(
                row().flex_wrap().children(
                    rules
                        .rules
                        .iter()
                        .enumerate()
                        .map(|(i, r)| self.rule_tag(i, r, cx)),
                ),
            )
        })
    }
}

impl Panel {
    fn preview(&self, cx: &Context<Self>) -> Div {
        let mut pane = card();
        let Some(plan) = &self.plan else {
            if matches!(self.phase, Phase::Preparing) {
                return pane.child(tr("arc-preparing"));
            }
            return pane.child(row().child(label(tr("arc-failed"))).child(action(
                "arc-retry",
                false,
                cx,
                |s, _, cx| {
                    s.error = None;
                    s.prepare(cx);
                },
            )));
        };
        let mut summary = row().child(
            label(format!(
                "{}  ·  {}  ·  {}",
                crate::i18n::counted("file-count", plan.files as usize),
                ltr(file_size(plan.bytes)),
                crate::i18n::counted("arc-excluded", plan.excluded)
            ))
            .font_weight(FontWeight::SEMIBOLD),
        );
        if !plan.entries.is_empty() {
            summary = summary.child(action(
                if self.contents {
                    "arc-back"
                } else {
                    "arc-contents"
                },
                false,
                cx,
                |s, _, cx| {
                    s.contents = !s.contents;
                    s.detail = 0;
                    cx.notify();
                },
            ));
        }
        pane = pane.child(summary);
        if !self.include.is_empty() && !self.contents {
            pane = pane.child(row().justify_end().child(action(
                "arc-undo",
                false,
                cx,
                |s, _, cx| {
                    s.include.clear();
                    s.prepare(cx);
                },
            )));
        }
        let count = if self.contents {
            plan.entries.len()
        } else {
            plan.notices.len()
        };
        if count > 0 {
            let end = (self.detail + 5).min(count);
            let mut line = row().child(
                label(format!(
                    "{}   {}",
                    tr(if self.contents {
                        "arc-contents"
                    } else {
                        "arc-notices"
                    }),
                    ltr(format!("{}–{} / {count}", self.detail + 1, end))
                ))
                .text_size(px(12.)),
            );
            if self.detail > 0 {
                line = line.child(action("‹", false, cx, |s, _, cx| {
                    s.detail = s.detail.saturating_sub(5);
                    cx.notify();
                }));
            }
            if end < count {
                line = line.child(action("›", false, cx, move |s, _, cx| {
                    s.detail = end;
                    cx.notify();
                }));
            }
            pane = pane.child(line);
            for index in self.detail..end {
                let (name, path, reason, optional) = if self.contents {
                    let entry = &plan.entries[index];
                    (&entry.name, &entry.source, None, false)
                } else {
                    let notice = &plan.notices[index];
                    (
                        &notice.name,
                        &notice.path,
                        Some(&notice.reason),
                        notice.optional,
                    )
                };
                let mut line = row().child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(
                            label(display_path(Path::new(name)))
                                .truncate()
                                .text_ellipsis_middle(),
                        )
                        .when_some(reason, |line, reason| line.child(small(reason))),
                );
                if optional {
                    let version = self.version;
                    let path = path.clone();
                    line = line.child(button(("include", index), "arc-include", false).on_click(
                        cx.listener(move |s, _, _, cx| {
                            if s.version == version && s.include.insert(path.clone()) {
                                s.prepare(cx);
                            }
                        }),
                    ));
                }
                pane = pane.child(line);
            }
        }
        pane
    }
    fn summary(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let level = match opt.compression {
            Compression::Store => "arc-store",
            Compression::Fast => "arc-fast",
            Compression::Balanced => "arc-balanced",
            Compression::Maximum => "arc-max",
        };
        let format = match opt.format {
            Format::Zip => "ZIP",
            Format::SevenZip => "7z",
        };
        let mut parts = vec![format.to_owned(), tr(level)];
        if let Some(plan) = &self.plan
            && plan.excluded > 0
        {
            parts.push(crate::i18n::counted("arc-excluded", plan.excluded));
        }
        row()
            .child(div().flex_1().min_w_0().child(hint(parts.join("  ·  "))))
            .child(action(
                if self.expanded {
                    "arc-less"
                } else {
                    "arc-more"
                },
                false,
                cx,
                |s, w, cx| {
                    if s.expanded && !s.pattern.trim().is_empty() {
                        s.focus_field(Field::Pattern, w, cx);
                        return;
                    }
                    s.expanded = !s.expanded;
                    s.scroll.set_offset(Default::default());
                    if !s.expanded && s.field == Some(Field::Pattern) {
                        s.field = None;
                    }
                    cx.notify();
                },
            ))
    }

    #[cfg(target_os = "macos")]
    fn show_in_picker(&self, cx: &Context<Self>) -> impl IntoElement {
        let key = ShowIn::CHOICES
            .iter()
            .find(|(value, _)| *value == self.show_in)
            .unwrap()
            .1;
        target("arc-show-in")
            .debug_selector(|| "arc-show-in".to_owned())
            .aria_label(tr("arc-show-in"))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .child(tr(key))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .size(px(21.))
                    .bg(rgba(0x88888826))
                    .child(crate::icon("M6 9l6-6 6 6M6 15l6 6 6-6", 13., 0x86868b)),
            )
            .on_click(cx.listener(|s, _, w, cx| {
                let panel = cx.weak_entity();
                crate::macos::menu::choose_value(
                    &ShowIn::CHOICES,
                    s.show_in,
                    move |value, cx| {
                        let _ = panel.update(cx, |s, cx| {
                            s.show_in = value;
                            cx.notify();
                        });
                    },
                    w,
                    cx,
                );
            }))
    }

    #[cfg(not(target_os = "macos"))]
    fn show_in_picker(&self, cx: &Context<Self>) -> impl IntoElement {
        row()
            .flex_wrap()
            .children(ShowIn::CHOICES.map(|(value, key)| {
                action(key, self.show_in == value, cx, move |s, _, cx| {
                    s.show_in = value;
                    cx.notify();
                })
            }))
    }

    fn destination(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let field = |key| {
            row()
                .min_h(px(40.))
                .flex_wrap()
                .child(label(tr(key)).min_w(px(84.)))
        };
        let divider = || div().h(px(1.)).bg(rgba(0x8888882b));
        let folder = self
            .folder
            .file_name()
            .map(|name| display_path(Path::new(name)))
            .unwrap_or_else(|| {
                if self.folder.is_absolute() {
                    display_path(&self.folder)
                } else {
                    tr("arc-destination")
                }
            });
        let mut card = card()
            .gap_0()
            .py(px(2.))
            .child(
                field("arc-filename").child(
                    row()
                        .w(px(224.))
                        .child(self.input("arc-name", Field::Name, cx))
                        .child(small(format!(".{}", opt.format.extension()))),
                ),
            )
            .child(divider())
            .child(field("arc-show-in").child(self.show_in_picker(cx)))
            .child(divider())
            .child(
                field("arc-save-in").child(
                    target("arc-destination")
                        .debug_selector(|| "arc-destination".into())
                        .aria_label(tr("arc-destination"))
                        .cursor_pointer()
                        .max_w(px(242.))
                        .rounded(px(7.))
                        .px(px(12.))
                        .py(px(4.))
                        .bg(rgba(0x88888826))
                        .hover(|s| s.bg(rgba(0x88888847)))
                        .child(div().truncate().text_ellipsis_middle().child(folder))
                        .on_click(cx.listener(|s, _, w, cx| s.choose(w, cx))),
                ),
            )
            .child(divider())
            .child(field("arc-password").children(self.protection_choices(opt, cx)));
        if opt.protection == Protection::Ask {
            card = card.child(div().pb(px(10.)).child(self.password_fields(cx)));
        }
        card
    }

    fn body(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(10.)).pb(px(10.));
        if self.mode == Mode::Create {
            body = body
                .child(self.destination(opt, cx))
                .child(self.summary(opt, cx));
            if !self.expanded {
                return body;
            }
        }
        if self.mode != Mode::App {
            let custom = self.patch != Overrides::default()
                || (!self.use_app_defaults && self.shelf != Overrides::default());
            let hint_key = if self.mode == Mode::Create {
                "arc-operation-hint"
            } else {
                "arc-shelf-hint"
            };
            body = body.child(
                row()
                    .child(div().flex_1().min_w_0().child(hint(tr(hint_key))))
                    .when(custom, |row| {
                        row.child(action("arc-reset", false, cx, |s, _, cx| {
                            s.use_defaults(cx);
                        }))
                    })
                    .when(!custom, |row| row.child(small(tr("arc-inherited")))),
            );
        }
        body = body
            .child(self.controls(opt, cx))
            .child(self.rules(opt, cx));
        if self.mode == Mode::Create {
            body = body.child(self.preview(cx));
        }
        body
    }

    fn status(&self, cx: &Context<Self>) -> Div {
        let Phase::Writing(output) = &self.phase else {
            unreachable!()
        };
        let mut body = div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_3()
            .child(crate::icon(
                "M3 4h18v5H3zM5 9v11h14V9M10 13h4",
                28.,
                0x087aff,
            ))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(
                if self.progress.cancel.load(Ordering::Acquire) {
                    "arc-cancelling"
                } else {
                    "arc-writing"
                },
            )))
            .child(
                small(display_path(Path::new(
                    output.file_name().unwrap_or_default(),
                )))
                .truncate()
                .max_w(px(330.)),
            );
        if let Some(plan) = &self.plan {
            let bytes = self.progress.bytes.load(Ordering::Relaxed);
            let count = self.progress.files.load(Ordering::Relaxed);
            let (frac, description) = if plan.bytes > 0 {
                (
                    bytes as f32 / plan.bytes as f32,
                    format!("{} / {}", file_size(bytes), file_size(plan.bytes)),
                )
            } else {
                (
                    count as f32 / plan.entries.len() as f32,
                    format!("{count} / {}", plan.entries.len()),
                )
            };
            body = body
                .child(
                    div()
                        .w(px(320.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(rgba(0x88888832))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(px(320. * frac.min(1.)))
                                .bg(rgb(0x087aff)),
                        ),
                )
                .child(small(description));
        }
        body.child(action("cancel", false, cx, |s, w, cx| s.close(w, cx)))
    }

    fn header(&self, opt: &Options, dark: bool, cx: &Context<Self>) -> Div {
        let enabled = matches!(self.phase, Phase::Idle)
            && self.plan.is_some()
            && self.output(opt).is_some()
            && self.invalid(opt, cx).is_none();
        let submit = if matches!(self.phase, Phase::Failed) {
            action("arc-retry", true, cx, |s, _, cx| {
                s.error = None;
                s.prepare(cx);
            })
        } else {
            button("arc-start", "arc-continue", true)
                .when(!enabled, |el| el.opacity(0.45).cursor_default())
                .when(enabled, |el| {
                    el.on_click(cx.listener(|s, _, w, cx| s.start(w, cx)))
                })
        };
        self.action_header(
            match opt.format {
                Format::Zip => "arc-create-zip",
                Format::SevenZip => "arc-create-7z",
            },
            submit,
            dark,
            cx,
        )
    }

    pub(super) fn action_header(
        &self,
        title: &'static str,
        submit: Stateful<Div>,
        dark: bool,
        cx: &Context<Self>,
    ) -> Div {
        let arrow = if rtl() {
            "M9 5l7 7-7 7"
        } else {
            "M15 5l-7 7 7 7"
        };
        row()
            .flex_none()
            .h(px(36.))
            .gap(px(8.))
            .child(
                target("arc-return")
                    .debug_selector(|| "arc-return".into())
                    .aria_label(tr("arc-return"))
                    .size(px(32.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(rgba(0x88888826))
                    .hover(|s| s.bg(rgba(0x88888847)))
                    .child(crate::icon(
                        arrow,
                        16.,
                        if dark { 0xf6f6f7 } else { 0x555558 },
                    ))
                    .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(rtl(), |s| s.text_right())
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(title)))
                    .child(small(crate::i18n::counted(
                        if self.sources.iter().any(|s| s.directory) {
                            "item-count"
                        } else {
                            "file-count"
                        },
                        self.sources.len(),
                    ))),
            )
            .child(submit.h(px(29.)).px(px(14.)).text_size(px(13.)))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(13.))
            .line_height(px(18.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .text_color(rgb(if dark { 0xf6f6f7 } else { 0x262628 }));
        if self.rename.is_some() || self.files.is_some() {
            content =
                content
                    .size_full()
                    .p(px(12.))
                    .bg(rgb(if dark { 0x29292c } else { 0xfafafa }));
        }
        if let Some(sheet) = &self.files {
            return sheet.render(self, content, dark, cx);
        }
        if let Some(rename) = &mut self.rename {
            rename.sync_language(&self.sources);
        }
        if let Some(rename) = &self.rename {
            return rename.render(self, content, dark, window, cx);
        }
        let opt = self.options(cx);
        let error = self.error.clone().or_else(|| {
            if self.mode == Mode::Create {
                self.invalid(&opt, cx)
            } else {
                cx.try_global::<Defaults>().and_then(|d| d.error.clone())
            }
        });
        let show_note = error.is_some() || self.message.is_some();
        let note = if let Some(e) = error {
            small(e).text_color(rgb(0xda463c))
        } else {
            small(self.message.clone().unwrap_or_default())
        };
        if self.embedded() && self.mode == Mode::App {
            return content.child(self.body(&opt, cx)).child(note);
        }
        let create = self.mode == Mode::Create;
        content = content
            .size_full()
            .p(px(if create { 12. } else { 18. }))
            .bg(rgb(if dark { 0x29292c } else { 0xfafafa }));
        if self.busy() {
            window.request_animation_frame();
            return content.child(self.status(cx));
        }
        if create {
            content = content.child(self.header(&opt, dark, cx));
        }
        content = content
            .child(
                div()
                    .id("archive-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(self.body(&opt, cx)),
            )
            .when(show_note, |s| s.child(note));
        if create {
            return content;
        }
        content.child(
            row()
                .justify_end()
                .border_t_1()
                .border_color(rgba(0x88888836))
                .pt(px(12.))
                .child(action("done", true, cx, |s, w, cx| s.close(w, cx))),
        )
    }
}
