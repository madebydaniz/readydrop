use super::*;
use crate::{i18n::rtl, shelf::file_size, target};
use gpui::{Div, FontWeight, KeyDownEvent, Stateful, WindowAppearance, div, rgb, rgba};
use zeroize::Zeroize;

fn row() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .when(rtl(), |s| s.flex_row_reverse())
}
fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(9.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(rgba(0x88889013))
}
fn label(text: impl Into<String>) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
fn small(text: impl Into<String>) -> Div {
    div()
        .text_size(px(11.5))
        .line_height(px(16.))
        .opacity(0.75)
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
fn button(id: impl Into<gpui::ElementId>, key: &'static str, active: bool) -> Stateful<Div> {
    let title = if matches!(key, "ZIP" | "7z" | "×" | "+" | "‹" | "›") {
        key.into()
    } else {
        tr(key)
    };
    target(id)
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
            s.bg(rgb(0x087aff))
                .text_color(rgb(0xffffff))
                .hover(|s| s.bg(rgb(0x006be2)))
        })
        .when(!active, |s| {
            s.bg(rgba(0x88888826)).hover(|s| s.bg(rgba(0x88888847)))
        })
        .child(title)
}
fn action(
    key: &'static str,
    active: bool,
    cx: &Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window, &mut Context<Panel>) + 'static,
) -> Stateful<Div> {
    button(key, key, active).on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
fn toggle(
    key: &'static str,
    checked: bool,
    cx: &Context<Panel>,
    f: impl Fn(&mut Panel, &mut Context<Panel>) + 'static,
) -> Div {
    row().child(label(tr(key))).child(
        target(key)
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
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.key == "escape" {
            if self.field.take().is_some() {
                cx.notify();
                cx.stop_propagation();
            } else if self.owner.is_some() {
                self.close(w, cx);
            }
            return;
        }
        let Some(field) = self.field else {
            return;
        };
        if self.busy() || matches!(self.phase, Phase::Done(..)) {
            return;
        }
        cx.stop_propagation();
        let shortcut = key.modifiers.platform || key.modifiers.control;
        let value: &mut String = match field {
            Field::Password => &mut self.form.password,
            Field::Confirm => &mut self.form.confirm,
            Field::Pattern => &mut self.pattern,
            Field::Name => &mut self.name,
        };
        let text = match key.key.as_str() {
            "a" if shortcut => {
                self.selected = true;
                cx.notify();
                return;
            }
            "v" if shortcut => cx.read_from_clipboard().and_then(|v| v.text()),
            "enter" | "tab" => {
                if field == Field::Pattern && !self.pattern.is_empty() {
                    self.apply_rule(cx);
                } else {
                    self.field = if field == Field::Password {
                        Some(Field::Confirm)
                    } else {
                        None
                    };
                    self.selected = true;
                    cx.notify();
                }
                return;
            }
            "delete" | "backspace" => {
                if self.selected {
                    value.zeroize();
                } else {
                    value.pop();
                }
                Some(String::new())
            }
            "space" => Some(" ".into()),
            _ if !shortcut => key.key_char.clone(),
            _ => None,
        };
        if let Some(text) = text {
            let text = Zeroizing::new(text);
            if self.selected {
                value.zeroize();
            }
            self.selected = false;
            value.extend(text.chars().filter(|c| !c.is_control()));
            self.error = None;
            self.message = None;
            if field == Field::Name {
                self.prepare(cx);
            }
            cx.notify();
        }
    }

    fn input(&self, key: &'static str, field: Field, cx: &Context<Self>) -> Stateful<Div> {
        let value: &str = match field {
            Field::Name => &self.name,
            Field::Pattern => &self.pattern,
            Field::Password => &self.form.password,
            Field::Confirm => &self.form.confirm,
        };
        let focused = self.field == Some(field);
        let mut show = if value.is_empty() {
            tr(key)
        } else if !self.form.visible && matches!(field, Field::Password | Field::Confirm) {
            "•".repeat(value.chars().count())
        } else {
            value.to_string()
        };
        if focused && !self.selected {
            show.push('│');
        }
        target(key)
            .aria_label(tr(key))
            .cursor_text()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .border_1()
            .border_color(if focused {
                rgba(0x087affff)
            } else {
                rgba(0x88888846)
            })
            .bg(if focused && self.selected {
                rgba(0x088aff29)
            } else {
                rgba(0x88888810)
            })
            .h(px(29.))
            .px(px(8.))
            .rounded(px(7.))
            .child(
                label(show)
                    .truncate()
                    .when(value.is_empty(), |s| s.opacity(0.55)),
            )
            .on_click(cx.listener(move |this, _, w, cx| {
                w.focus(&this.focus, cx);
                this.selected = this.field != Some(field);
                this.field = Some(field);
                cx.notify();
            }))
    }

    fn controls(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let format = row().child(label(tr("arc-format"))).children(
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
        let levels = row().flex_wrap().child(label(tr("arc-level"))).children(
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
        let mut password = card().child(
            row().flex_wrap().child(label(tr("arc-password"))).children(
                [
                    (Protection::Off, "arc-off"),
                    (Protection::Ask, "arc-ask"),
                    (Protection::Saved, "arc-default"),
                ]
                .map(|(v, key)| {
                    action(key, opt.protection == v, cx, move |s, _, cx| {
                        s.change(
                            Overrides {
                                protection: Some(v),
                                ..Default::default()
                            },
                            cx,
                        )
                    })
                }),
            ),
        );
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
            password = password.child(small(tr(if opt.format == Format::Zip {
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
        if (vault && self.form.editing)
            || (self.mode == Mode::Create && opt.protection == Protection::Ask)
        {
            password = password
                .child(
                    row()
                        .child(self.input("arc-password", Field::Password, cx))
                        .child(self.input("arc-confirm", Field::Confirm, cx))
                        .child(action(
                            if self.form.visible {
                                "arc-hide"
                            } else {
                                "arc-show"
                            },
                            false,
                            cx,
                            |s, _, cx| {
                                s.form.visible = !s.form.visible;
                                cx.notify();
                            },
                        )),
                )
                .when(vault, |el| {
                    el.child(row().justify_end().child(action(
                        "arc-save-secret",
                        true,
                        cx,
                        |s, _, cx| s.vault(false, cx),
                    )))
                });
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(card().child(format).child(levels))
            .child(password)
    }

    fn rules(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let rules = &opt.exclusions;
        let mut title = row().child(label(tr("arc-rules")).font_weight(FontWeight::SEMIBOLD));
        if self.mode == Mode::Shelf {
            let custom = self.shelf.exclusions.is_some();
            title = title
                .child(action("arc-inherit", !custom, cx, |s, _, cx| {
                    s.shelf.exclusions = None;
                    s.save_shelf(cx);
                    s.pattern.clear();
                    s.edit_rule = None;
                    cx.notify();
                }))
                .child(action("arc-custom", custom, cx, |s, _, cx| {
                    s.set_rules(s.options(cx).exclusions, cx)
                }));
        } else {
            title = title.child(action("arc-reset-rules", false, cx, |s, _, cx| {
                s.pattern.clear();
                s.edit_rule = None;
                s.set_rules(Exclusions::default(), cx);
            }));
        }
        let mut content = card()
            .child(title)
            .child(toggle("arc-mac", rules.mac, cx, |s, cx| {
                let mut r = s.options(cx).exclusions;
                r.mac = !r.mac;
                s.set_rules(r, cx);
            }))
            .child(small(".DS_Store, ._*, __MACOSX/"))
            .child(toggle("arc-git", rules.git, cx, |s, cx| {
                let mut r = s.options(cx).exclusions;
                r.git = !r.git;
                s.set_rules(r, cx);
            }))
            .child(small(tr("arc-globs")));
        for (i, rule) in rules.rules.iter().enumerate() {
            content = content.child(
                row()
                    .child(
                        button(
                            ("enable", i),
                            if rule.enabled { "arc-on" } else { "arc-off" },
                            rule.enabled,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let mut r = s.options(cx).exclusions;
                            if let Some(rule) = r.rules.get_mut(i) {
                                rule.enabled = !rule.enabled;
                                s.set_rules(r, cx);
                            }
                        })),
                    )
                    .child(label(&rule.pattern).truncate())
                    .child(button(("edit", i), "arc-edit", false).on_click(cx.listener(
                        move |s, _, w, cx| {
                            if let Some(rule) = s.options(cx).exclusions.rules.get(i) {
                                s.edit_rule = Some(i);
                                s.pattern = rule.pattern.clone();
                                s.field = Some(Field::Pattern);
                                s.selected = true;
                                w.focus(&s.focus, cx);
                                cx.notify();
                            }
                        },
                    )))
                    .child(button(("remove", i), "×", false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            let mut r = s.options(cx).exclusions;
                            if i < r.rules.len() {
                                r.rules.remove(i);
                                s.edit_rule = None;
                                s.pattern.clear();
                                s.set_rules(r, cx);
                            }
                        },
                    ))),
            );
        }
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
                        s.pattern.clear();
                        s.edit_rule = None;
                        s.error = None;
                        cx.notify();
                    }))
                }),
        );
        if !self.pattern.is_empty()
            && let Err(e) = plan::validate(self.pattern.trim())
        {
            content = content.child(small(e).text_color(rgb(0xd94a3b)));
        }
        content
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
                "{}  ·  {}",
                crate::i18n::counted("file-count", plan.files as usize),
                file_size(plan.bytes)
            ))
            .font_weight(FontWeight::SEMIBOLD),
        );
        if !self.include.is_empty() {
            summary = summary.child(action("arc-undo", false, cx, |s, _, cx| {
                s.include.clear();
                s.prepare(cx);
            }));
        }
        pane = pane.child(summary);
        let count = plan.notices.len();
        if count > 0 {
            let end = (self.detail + 5).min(count);
            let mut line = row().child(
                label(format!(
                    "{}   {}–{} / {count}",
                    tr("arc-notices"),
                    self.detail + 1,
                    end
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
            for (i, n) in plan.notices[self.detail..end].iter().enumerate() {
                let path = n.path.clone();
                let mut line = row().child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(
                            label(path.to_string_lossy())
                                .truncate()
                                .text_ellipsis_middle(),
                        )
                        .child(small(n.reason.clone())),
                );
                if n.optional {
                    line = line.child(button(("include", i), "arc-include", false).on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.include.insert(path.clone());
                            s.prepare(cx);
                        }),
                    ));
                }
                pane = pane.child(line);
            }
        }
        pane
    }
    fn body(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(10.)).pb(px(10.));
        if self.mode == Mode::Create {
            body = body
                .child(
                    card()
                        .child(
                            row()
                                .child(self.input("arc-name", Field::Name, cx))
                                .child(small(format!(".{}", opt.format.extension()))),
                        )
                        .child(
                            row()
                                .child(
                                    label(self.folder.to_string_lossy())
                                        .truncate()
                                        .text_ellipsis_middle(),
                                )
                                .child(action("arc-destination", false, cx, |s, _, cx| {
                                    s.choose(cx)
                                })),
                        ),
                )
                .child(self.preview(cx));
        }
        if self.mode == Mode::Shelf {
            body = body.child(
                row()
                    .child(label(tr("arc-shelf-hint")).text_size(px(12.)))
                    .child(action("arc-reset", false, cx, |s, _, cx| {
                        s.shelf = Overrides::default();
                        s.edit_rule = None;
                        s.pattern.clear();
                        s.save_shelf(cx);
                        s.prepare(cx);
                    })),
            );
        }
        body = body
            .child(self.controls(opt, cx))
            .child(self.rules(opt, cx));
        if self.mode == Mode::Create && self.patch != Overrides::default() {
            body = body.child(
                row()
                    .justify_end()
                    .flex_wrap()
                    .child(action("arc-save-shelf", false, cx, |s, _, cx| {
                        s.shelf.merge(&s.patch);
                        s.save_shelf(cx);
                        s.message = Some(tr("arc-saved"));
                        cx.notify();
                    }))
                    .child(action("arc-save-app", false, cx, |s, _, cx| {
                        s.save_defaults(s.patch.apply(cx.global::<Defaults>().options.clone()), cx);
                        s.message = Some(tr("arc-saved"));
                    })),
            );
        }
        body
    }

    fn status(&self, cx: &Context<Self>) -> Div {
        let output = match &self.phase {
            Phase::Writing(path) | Phase::Done(_, path) => path.clone(),
            _ => unreachable!(),
        };
        let mut body = div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_3();
        let done = matches!(self.phase, Phase::Done(..));
        body = body
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .size(px(56.))
                    .bg(rgba(0x087aff1a))
                    .child(crate::icon(
                        if done {
                            "M5 12l5 5L19 6"
                        } else {
                            "M3 4h18v5H3zM5 9v11h14V9M10 13h4"
                        },
                        28.,
                        0x087aff,
                    )),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(18.))
                    .child(tr(match self.phase {
                        Phase::Done(..) => "arc-done",
                        _ if self.progress.cancel.load(Ordering::Acquire) => "arc-cancelling",
                        _ => "arc-writing",
                    })),
            )
            .child(small(output.to_string_lossy()));
        if let Phase::Done(bytes, _) = self.phase {
            let open = output.clone();
            body = body
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(file_size(bytes)),
                )
                .child(
                    row()
                        .child(action("arc-open", false, cx, move |_, _, cx| {
                            let path = open.clone();
                            cx.defer(move |cx| cx.open_with_system(&path));
                        }))
                        .child(action(
                            if cfg!(target_os = "macos") {
                                "reveal"
                            } else {
                                "arc-reveal"
                            },
                            false,
                            cx,
                            move |_, _, cx| {
                                let path = output.clone();
                                cx.defer(move |cx| cx.reveal_path(&path));
                            },
                        )),
                );
        } else if let Some(plan) = &self.plan {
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
        body
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let opt = self.options(cx);
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(13.))
            .line_height(px(18.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .text_color(rgb(if dark { 0xf6f6f7 } else { 0x262628 }));
        let error = self.error.clone().or_else(|| {
            if self.mode == Mode::Create {
                self.invalid(&opt, cx)
            } else {
                cx.try_global::<Defaults>().and_then(|d| d.error.clone())
            }
        });
        let note = if let Some(e) = error {
            small(e).text_color(rgb(0xda463c))
        } else {
            small(self.message.clone().unwrap_or_default())
        };
        if self.owner.is_none() {
            return content.child(self.body(&opt, cx)).child(note);
        }
        content = content
            .size_full()
            .p(px(18.))
            .bg(rgb(if dark { 0x29292c } else { 0xfafafa }));
        let done = matches!(self.phase, Phase::Done(..));
        let busy = self.busy();
        if busy || done {
            if busy {
                window.request_animation_frame();
            }
            content = content.child(self.status(cx));
        } else {
            let modes = [
                (Mode::Create, "arc-create"),
                (Mode::Shelf, "arc-shelf"),
                (Mode::App, "archives"),
            ];
            let tabs = row()
                .justify_center()
                .flex_wrap()
                .children(modes.map(|(mode, key)| {
                    action(key, self.mode == mode, cx, move |s, _, cx| {
                        if s.mode == mode {
                            return;
                        }
                        s.mode = mode;
                        s.message = None;
                        s.error = None;
                        s.form = Form::default();
                        s.edit_rule = None;
                        s.field = None;
                        s.pattern.clear();
                        s.prepare(cx);
                    })
                }));
            content = content
                .child(tabs)
                .child(
                    div()
                        .id("archive-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(self.body(&opt, cx)),
                )
                .child(note);
        }
        let mut footer = row()
            .justify_end()
            .border_t_1()
            .border_color(rgba(0x88888836))
            .pt(px(12.));
        let create = self.mode == Mode::Create && !done;
        footer = footer.child(action(
            if create { "cancel" } else { "done" },
            !create,
            cx,
            |s, w, cx| s.close(w, cx),
        ));
        if create && !busy {
            let enabled = matches!(self.phase, Phase::Idle)
                && self.plan.is_some()
                && self.invalid(&opt, cx).is_none();
            footer = footer.child(
                button("arc-start", "arc-start", true)
                    .when(!enabled, |el| el.opacity(0.45).cursor_default())
                    .when(enabled, |el| {
                        el.on_click(cx.listener(|s, _, _, cx| s.start(cx)))
                    }),
            );
        }
        content.child(footer)
    }
}
