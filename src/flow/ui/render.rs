use super::controls::{detail, error, heading, muted};
use super::*;
use gpui::Stateful;

fn stack() -> Div {
    div().flex().flex_col().gap(px(9.)).flex_none()
}
fn entry(id: impl Into<gpui::ElementId>, title: String) -> Stateful<Div> {
    row()
        .id(id)
        .px(px(9.))
        .h(px(32.))
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|r| r.bg(rgba(0x88888821)))
        .aria_label(title.clone())
        .child(label(title).truncate())
        .child(if crate::i18n::rtl() { "‹" } else { "›" })
}
impl Panel {
    fn tools(&self, cx: &Context<Self>) -> Div {
        let mut body = stack();
        for (i, key) in ["flow-photo", "flow-pdf"].into_iter().enumerate() {
            let mut list = card()
                .gap(px(1.))
                .child(row().px(px(9.)).child(heading(tr(key))));
            for t in Tool::ALL.into_iter().skip(i * 4).take(4) {
                list = list.child(
                    entry(t.label(), tr(t.label()))
                        .debug_selector(move || t.label().into())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.screen == Screen::Change {
                                let opt = v.defaults(cx).get(t);
                                let step = v.step_mut();
                                if step.tool != t {
                                    step.tool = t;
                                    step.options = opt;
                                }
                                v.edit(v.active, cx);
                            } else {
                                v.add(t, cx)
                            }
                        })),
                )
            }
            body = body.child(list);
        }
        if !self.plan.steps.is_empty() {
            return body;
        }
        let mut library = card()
            .gap(px(1.))
            .child(row().px(px(9.)).child(heading(tr("flow-library"))));
        if let Some(store) = cx.try_global::<Store>() {
            if store.unreadable {
                library = library.child(error("flow-store-error"))
            }
            for (i, name) in store.library.recipes.keys().enumerate() {
                let name = name.clone();
                library = library.child(entry(("recipe", i), name.clone()).on_click(cx.listener(
                    move |v, _, _, cx| {
                        if let Some(r) = cx.global::<Store>().library.recipes.get(&name) {
                            v.mode = Mode::Flow;
                            v.plan.load(r);
                            v.fields[4] = name.clone().into();
                            v.edit(0, cx)
                        }
                    },
                )))
            }
        }
        for (i, k) in ["flow-web", "flow-example", "flow-chain"]
            .into_iter()
            .enumerate()
        {
            library = library.child(entry(k, tr(k)).on_click(cx.listener(move |v, _, _, cx| {
                let d = v.defaults(cx);
                v.mode = Mode::Flow;
                v.plan.example(i, &d);
                v.edit(0, cx);
            })))
        }
        body.child(library)
    }
    fn configure(&self, cx: &Context<Self>) -> Div {
        let mut body = stack();
        if self.plan.steps.len() > 1 {
            body = body.child(self.steps(cx))
        }
        let active = self.active;
        let s = self.step();
        let mut actions = row()
            .when(!self.compact, |r| r.child(heading(tr(s.tool.label()))))
            .child(action("flow-change", false, cx, |v, _, cx| {
                v.go(Screen::Change, cx)
            }));
        if self.plan.steps.len() < MAX_STEPS {
            actions = actions.child(action("flow-add", false, cx, |v, _, cx| {
                v.go(Screen::Tools, cx)
            }))
        }
        if self.compact {
            body = body.child(row().child(heading(tr(s.tool.label()))))
        }
        body = body.child(actions);
        if let Err(e) = self.plan.preview()[active] {
            body = body.child(error(e))
        }
        body = body.child(self.controls(cx)).child(self.order(cx));
        if let Ok(outputs) = &self.plan.preview()[active]
            && outputs.len() > 1
        {
            let mut list = card().child(row().child(heading(tr("flow-outputs"))));
            for item in outputs {
                list = list.child(
                    row()
                        .child(
                            label(ltr(item.name.clone()))
                                .truncate()
                                .text_ellipsis_middle(),
                        )
                        .child(muted(detail(item.kind))),
                )
            }
            body = body.child(list)
        }
        let inherited = self.defaults(cx).get(s.tool);
        let scope = if s.options != inherited {
            "flow-run-only"
        } else if self.shelf.custom(s.tool) {
            "flow-shelf"
        } else {
            "flow-app"
        };
        body.child(
            row()
                .child(label(tr(scope)))
                .child(action("flow-defaults", false, cx, |v, _, cx| {
                    v.go(Screen::Defaults, cx)
                }))
                .child(action("flow-save-as", false, cx, |v, _, cx| {
                    v.go(Screen::Save, cx)
                })),
        )
    }
    fn output(&self, cx: &Context<Self>) -> Div {
        let preview = self.plan.preview();
        let mut footer = card().gap(px(6.)).p(px(9.));
        if let Some(Ok(outputs)) = preview.last() {
            let first = &outputs[0];
            let suffix = if outputs.len() > 1 {
                format!("   + {}", outputs.len() - 1)
            } else {
                String::new()
            };
            footer = footer.child(
                row()
                    .child(heading(format!("{}{}", ltr(first.name.clone()), suffix)))
                    .child(muted(detail(first.kind))),
            )
        }
        footer = footer.child(
            row()
                .child(
                    label(ltr(self.dir.display().to_string()))
                        .truncate()
                        .text_ellipsis_middle(),
                )
                .child(action("arc-destination", false, cx, |v, w, cx| {
                    v.choose(w, cx)
                })),
        );
        if self.plan.steps.len() > 1 {
            footer = footer.child(toggle("flow-keep", self.keep, cx, |v, cx| {
                v.keep = !v.keep;
                cx.notify()
            }))
        } else if !self.step().tool.document() {
            footer = footer.child(toggle("flow-replace", self.replace, cx, |v, cx| {
                v.replace = !v.replace;
                cx.notify()
            }))
        }
        footer.child(form::hint(tr("flow-safe")))
    }
    fn preferences(&self, cx: &Context<Self>) -> Div {
        let s = self.step();
        let t = s.tool;
        let o = s.options;
        let mut body = stack().child(
            card()
                .child(heading(tr(t.label())))
                .child(form::hint(tr("flow-default-note")))
                .child(action("flow-reset-run", false, cx, move |v, _, cx| {
                    let options = v.defaults(cx).get(t);
                    v.step_mut().options = options;
                    v.edit(v.active, cx)
                })),
        );
        for shelf in [true, false] {
            let key = if shelf { "flow-shelf" } else { "flow-app" };
            let mut group = card().child(row().child(heading(tr(key))));
            let defaults = if shelf {
                self.defaults(cx)
            } else {
                cx.global::<Store>().library.defaults.clone()
            };
            let mut step = s.clone();
            step.options = defaults.get(t);
            group = group.child(small(self.summary(&step)));
            let mut actions = row();
            for reset in [false, true] {
                let key = if reset { "flow-reset" } else { "flow-apply" };
                let allowed = reset || (s.validate().is_ok() && (1..=100).contains(&o.quality));
                actions = actions.child(
                    button((key, usize::from(shelf)), key, ButtonStyle::Normal)
                        .when(!allowed, |b| b.opacity(0.45))
                        .when(allowed, |b| {
                            b.on_click(cx.listener(move |v, _, w, cx| {
                                let value = (!reset).then_some(o);
                                v.note = Some("flow-saved");
                                if shelf {
                                    v.shelf.set(t, value);
                                    if let Some(owner) = w.root::<ShelfWindow>().flatten() {
                                        owner.update(cx, |x, cx| {
                                            x.media = v.shelf.clone();
                                            cx.notify()
                                        })
                                    }
                                } else if cx
                                    .global_mut::<Store>()
                                    .update(|l| l.defaults.set(t, value))
                                    .is_err()
                                {
                                    v.note = Some("flow-store-error")
                                }
                                cx.notify()
                            }))
                        }),
                )
            }
            body = body.child(group.child(actions))
        }
        body
    }
    fn results(&self, cx: &Context<Self>) -> Div {
        let r = &self.report;
        let mut body = stack().child(
            row()
                .child(heading(format!(
                    "{} {}   ·   {} {}",
                    tr("flow-finished"),
                    r.files.len(),
                    tr("flow-errors"),
                    r.errors.len()
                )))
                .when(!self.quick_resize(), |b| {
                    b.child(action("flow-edit", false, cx, |v, _, cx| {
                        v.edit(v.active, cx)
                    }))
                }),
        );
        if r.cancelled {
            body = body.child(error("flow-stopped"))
        }
        if r.cancelled || !r.errors.is_empty() {
            body = body.child(row().child(action("flow-retry", false, cx, |v, w, cx| {
                v.start(true, w, cx)
            })))
        }
        for (i, name, key) in &r.errors {
            body = body.child(
                card()
                    .child(muted(format!("{}.  {}", i + 1, ltr(name.clone()))))
                    .child(error(key)),
            )
        }
        if self.quick_resize() {
            return body;
        }
        for f in &r.files {
            let same = f.after >= f.before
                && self
                    .plan
                    .steps
                    .iter()
                    .any(|s| Some(s.id) == f.key.producer() && s.tool == Optimize);
            body = body.child(
                card()
                    .child(
                        div().truncate().child(ltr(f
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned())),
                    )
                    .child(small(ltr(format!("{} B  →  {} B", f.before, f.after))))
                    .when(same, |b| b.child(small(tr("flow-no-win")))),
            )
        }
        body.child(muted(ltr(self.dir.display().to_string())))
            .when(!r.files.is_empty(), |b| {
                b.child(form::hint(tr("flow-drag")))
            })
    }
    fn top_action(&self, cx: &Context<Self>) -> Stateful<Div> {
        match self.screen {
            Screen::Edit if self.valid() && self.picker.is_none() => {
                action("flow-run", true, cx, |v, w, cx| v.start(false, w, cx))
            }
            Screen::Edit => button("flow-run", "flow-run", ButtonStyle::Primary)
                .opacity(0.4)
                .cursor_default(),
            Screen::Scan | Screen::Run => action("flow-cancel", false, cx, Self::back),
            Screen::Tools | Screen::Change => action(
                if self.compact {
                    "flow-wide"
                } else {
                    "flow-compact"
                },
                false,
                cx,
                |v, _, cx| {
                    v.compact = !v.compact;
                    cx.notify()
                },
            ),
            Screen::Save => action("flow-save", true, cx, |v, _, cx| v.save(cx)),
            Screen::Done => action("flow-return", true, cx, Self::back),
            _ => action("flow-done", true, cx, Self::back),
        }
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.screen == Screen::Edit && self.quick_resize() {
            return self.quick(w, cx);
        }
        let title = match self.screen {
            Screen::Scan => "flow-scan",
            Screen::Run => "flow-working",
            Screen::Pick => "flow-select",
            Screen::Save => "flow-save-as",
            Screen::Defaults => "flow-defaults",
            Screen::Done => "flow-result",
            Screen::Edit if self.mode == Mode::Quick => self.step().tool.label(),
            Screen::Edit => "flow-editor",
            Screen::Change => "flow-change",
            Screen::Tools if !self.plan.steps.is_empty() => "flow-add",
            _ => "flow-tools",
        };
        let dark = form::dark(w);
        let subtitle = if self.screen == Screen::Pick {
            format!(
                "{} · {} {}",
                tr(self.step().tool.label()),
                tr("flow-inputs"),
                self.step().inputs.len()
            )
        } else {
            format!(
                "{}   ·   {}",
                tr(if self.selected {
                    "flow-selection"
                } else {
                    "flow-originals"
                }),
                self.plan.files.len()
            )
        };
        let mut root = form::inline(&self.focus, dark)
            .on_key_down(cx.listener(Self::key))
            .child(form::header(
                subtitle,
                Self::back,
                title,
                self.top_action(cx),
                dark,
                cx,
            ));
        let body = match self.screen {
            Screen::Tools | Screen::Change => self.tools(cx),
            Screen::Edit => self.configure(cx),
            Screen::Pick => self.picker(cx),
            Screen::Defaults => self.preferences(cx),
            Screen::Save => {
                let exists = cx
                    .global::<Store>()
                    .library
                    .recipes
                    .contains_key(self.fields[4].trim());
                card()
                    .child(self.field_row("flow-title", Field::Title, cx))
                    .child(form::hint(tr("flow-rebind")))
                    .when(exists, |b| b.child(error("flow-existing")))
            }
            Screen::Scan | Screen::Run => {
                w.request_animation_frame();
                let idx = self.progress.stage.load(Relaxed);
                let mut status = card();
                if let Some(s) = self.plan.steps.get(idx) {
                    status = status.child(row().child(heading(format!(
                        "{} / {}   ·   {}",
                        idx + 1,
                        self.plan.steps.len(),
                        tr(s.tool.label())
                    ))))
                }
                status.child(small(format!(
                    "{} {}",
                    self.progress.done.load(Relaxed),
                    tr("flow-processed")
                )))
            }
            Screen::Done => self.results(cx),
        };
        if let Some(n) = self.note {
            root = root.child(small(tr(n)))
        }
        root = root.child(
            div()
                .id("flow-content")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(body),
        );
        if self.screen == Screen::Edit {
            root = root.child(self.output(cx))
        }
        root
    }
}
