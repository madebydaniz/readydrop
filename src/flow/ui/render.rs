use super::controls::{detail, error, heading, muted};
use super::*;
use crate::shelf::{file_size, file_size_change};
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
        for (key, tools) in [
            ("flow-photo", Tool::GROUPS[0]),
            ("flow-pdf", Tool::GROUPS[1]),
            ("md-documents", &[Markdown][..]),
            ("menu-text-actions", &[Extract][..]),
        ] {
            let mut list = card()
                .gap(px(1.))
                .child(row().px(px(9.)).child(heading(tr(key))));
            for &t in tools {
                list = list.child(
                    entry(t.label(), tr(t.label()))
                        .debug_selector(move || t.label().into())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.screen == Screen::Change {
                                let opt = v.defaults(cx).get(t);
                                let step = v.step_mut();
                                if step.tool != t {
                                    step.tool = t;
                                    step.sheets.clear();
                                    step.options = opt;
                                    let id = step.id;
                                    v.document_edits.remove(&id);
                                    v.inherited.insert(id);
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
                            v.load_recipe(r);
                            v.fields[Field::Title as usize] = name.clone().into();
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
                v.plan.example(i, &d);
                // The web preset fixes size and format. The PDF examples inherit tool options.
                v.inherited = v
                    .plan
                    .steps
                    .iter()
                    .filter(|_| i != 0)
                    .map(|s| s.id)
                    .collect();
                v.edit(0, cx);
            })))
        }
        body.child(card().child(
            entry("video-library", tr("video-library")).on_click(cx.listener(|_, _, w, cx| {
                if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    view.update(cx, |v, cx| {
                        v.restore_shelf(w, cx);
                        crate::flow::video::ui::open(v, None, w, cx);
                    });
                }
            })),
        ))
        .child(library)
    }
    fn configure(&self, cx: &Context<Self>) -> Div {
        let mut body = stack();
        if self.plan.steps.len() > 1 {
            body = body.child(self.steps(cx))
        }
        let active = self.active;
        let s = self.step();
        let mut actions = row().child(action("flow-change", false, cx, |v, _, cx| {
            v.go(Screen::Change, cx)
        }));
        if self.mode == Mode::Flow && self.plan.steps.len() < MAX_STEPS {
            actions = actions.child(action("flow-add", false, cx, |v, _, cx| {
                v.go(Screen::Tools, cx)
            }))
        }
        body = body
            .child(row().child(heading(tr(s.tool.label()))))
            .child(actions);
        let preview = self.plan.preview();
        if let Err(e) = preview[active] {
            body = body.child(error(e))
        }
        body = body.child(self.controls(cx)).child(self.order(cx));
        if let Ok(outputs) = &preview[active]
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
        } else if !self.step().tool.combined() {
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
                    v.step_mut().sheets.clear();
                    let id = v.step().id;
                    v.document_edits.remove(&id);
                    v.inherited.insert(id);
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
                let allowed = reset
                    || (s.validate().is_ok()
                        && (s.tool == Strip || (1..=100).contains(&o.quality)));
                actions = actions.child(
                    crate::ui::components::button::with_state(
                        (key, usize::from(shelf)),
                        key,
                        ButtonStyle::Normal,
                        allowed.into(),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        let value = (!reset).then_some(o);
                        v.note = Some("flow-saved");
                        if shelf {
                            v.shelf.set(t, value);
                            v.refresh_defaults(cx);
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
                    })),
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
                .child(heading(if self.is_quick() {
                    self.result_text(r)
                } else {
                    format!(
                        "{} {} · {} {}",
                        tr("flow-finished"),
                        r.files.len(),
                        tr("flow-errors"),
                        r.errors.len()
                    )
                }))
                .when(!self.is_quick(), |b| {
                    b.child(action("flow-edit", false, cx, |v, _, cx| {
                        v.edit(v.active, cx)
                    }))
                }),
        );
        if self.is_quick()
            && (self.step().tool.uses_ocr() || matches!(self.step().tool, Markdown | Optimize))
            && self.scan_errors().next().is_some()
        {
            let skipped = self.scan_errors().fold(
                card().child(heading(tr("flow-skipped"))),
                |list, (path, reason)| list.child(Model::scan_warning(path, reason)),
            );
            body = body.child(skipped);
        }
        for (i, f) in r.files.iter().enumerate() {
            if let Some(notes) = &f.markdown {
                let name = f
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let mut file = card().child(
                    row().child(label(ltr(name)).truncate()).child(
                        crate::ui::components::button::secondary(("md-view", i), "md-preview")
                            .on_click(cx.listener(move |v, _, _, cx| v.show_markdown(i, cx))),
                    ),
                );
                for key in notes {
                    file = file.child(form::hint(tr(key)))
                }
                if self.markdown_file == Some(i)
                    && let Some(preview) = &self.preview
                {
                    file = file.child(preview.clone()).child(action(
                        "md-copy",
                        false,
                        cx,
                        |v, _, cx| {
                            if let Some(p) = &v.preview {
                                p.update(cx, |t, cx| t.copy(true, cx))
                            }
                        },
                    ));
                }
                body = body.child(file);
            }
        }
        if self.markdown_file.is_none()
            && let Some(preview) = &self.preview
        {
            body = body.child(
                card()
                    .child(row().child(heading("TXT · UTF-8".into())).child(action(
                        "ocr-copy",
                        false,
                        cx,
                        |v, _, cx| {
                            if let Some(preview) = &v.preview {
                                preview.update(cx, |v, cx| v.copy(true, cx))
                            }
                        },
                    )))
                    .child(preview.clone()),
            );
        }
        if r.text.blank + r.text.empty > 0 {
            body = body.child(form::hint(format!(
                "{} {} · {} {}",
                tr("ocr-blank"),
                r.text.blank,
                tr("ocr-empty"),
                r.text.empty
            )))
        }
        if self.offer_alternate() {
            body = body.child(self.save_in(cx));
        }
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
        for (name, before, attempted, after) in &r.intermediate_compressions {
            body = body.child(compression_result(
                name.clone(),
                *before,
                *attempted,
                *after,
            ));
        }
        for (index, f) in r.files.iter().enumerate() {
            if let Some(attempted) = f.attempted {
                let name = f
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                body = body.child(compression_result(name, f.before, attempted, f.after));
                continue;
            }
            if self.is_quick() && self.step().tool != Optimize {
                continue;
            }
            let same = f.after >= f.before
                && self
                    .plan
                    .steps
                    .iter()
                    .any(|s| Some(s.id) == f.key.producer() && s.tool == Optimize);
            body = body.child(
                card()
                    .debug_selector(move || format!("file-size-result-{index}"))
                    .child(
                        div().truncate().child(ltr(f
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned())),
                    )
                    .child(small(ltr(file_size_change(f.before, f.after))))
                    .when(same, |b| b.child(small(tr("flow-no-win")))),
            )
        }
        if self.is_quick() {
            return body;
        }
        body.child(muted(ltr(self.dir.display().to_string())))
            .when(!r.files.is_empty(), |b| {
                b.child(form::hint(tr("flow-drag")))
            })
    }
    fn top_action(&self, cx: &Context<Self>) -> Option<form::Button> {
        Some(match self.screen {
            Screen::Edit => form::submit(
                "flow-run",
                "flow-run",
                self.valid() && self.model_problem(cx).is_none() && self.picker.is_none(),
                cx,
                |v, w, cx| v.start(false, w, cx),
            ),
            Screen::Scan | Screen::Run => action("flow-cancel", false, cx, Self::back),
            Screen::Tools | Screen::Change => return None,
            Screen::Save => action("flow-save", true, cx, |v, _, cx| v.save(cx)),
            Screen::Done => action("flow-return", true, cx, Self::back),
            _ => action("flow-done", true, cx, Self::back),
        })
    }
}
fn compression_result(name: String, before: u64, attempted: u64, after: u64) -> Div {
    let mut result = card().child(label(ltr(name)).truncate().flex_none());
    for (key, bytes) in [
        ("compress-input", before),
        ("compress-attempt", attempted),
        ("compress-final", after),
        ("compress-saved", before - after),
    ] {
        result = result.child(
            row()
                .child(label(tr(key)))
                .child(small(ltr(file_size(bytes)))),
        );
    }
    result.when(after == before, |r| r.child(form::hint(tr("flow-no-win"))))
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_quick() && matches!(self.screen, Screen::Scan | Screen::Edit) {
            return self.quick(w, cx);
        }
        let title = match self.screen {
            Screen::Scan => "flow-scan",
            Screen::Run => "flow-working",
            Screen::Pick => "flow-select",
            Screen::Save => "flow-save-as",
            Screen::Defaults => "flow-defaults",
            Screen::Done => "flow-result",
            Screen::Edit if matches!(self.mode, Mode::Quick(_)) => self.step().tool.label(),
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
                small(subtitle),
                Self::back,
                title,
                self.top_action(cx),
                dark,
                cx,
            ));
        let body = match self.screen {
            Screen::Tools | Screen::Change => self.tools(cx),
            Screen::Edit => self.configure(cx),
            Screen::Pick => self.input_list(cx),
            Screen::Defaults => self.preferences(cx),
            Screen::Save => {
                let exists = cx
                    .global::<Store>()
                    .library
                    .recipes
                    .contains_key(self.fields[Field::Title as usize].trim());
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
                let pages = self.progress.pages.load(Relaxed);
                if pages > 0
                    && let Some(s) = self.plan.steps.get(idx)
                {
                    status = status.child(small(format!(
                        "{} {}/{} · {} {}/{}",
                        tr("flow-inputs"),
                        self.progress.file.load(Relaxed),
                        s.inputs.len(),
                        tr("flow-page"),
                        self.progress.page.load(Relaxed),
                        pages
                    )));
                }
                status.child(small(format!(
                    "{} {}",
                    self.progress.done.load(Relaxed),
                    tr("flow-processed")
                )))
            }
            Screen::Done => self.results(cx),
        };
        if self.is_quick() && matches!(self.screen, Screen::Pick | Screen::Done | Screen::Run) {
            let content = if let Some(n) = self.note {
                form::stack().child(small(tr(n))).child(body)
            } else {
                body
            };
            return root.child(
                form::scroll("flow-content", &self.scroll).child(self.fit_body(content, cx)),
            );
        }
        if self.screen == Screen::Edit
            && let Some(n) = self.model_problem(cx)
        {
            root = root.child(
                row()
                    .child(error(n))
                    .when(!self.step().tool.uses_ocr(), |r| r.child(Self::manage(cx))),
            );
        }
        if let Some(n) = self.note {
            root = root.child(small(tr(n)))
        }
        root = root.child(form::scroll("flow-content", &self.scroll).child(body));
        if self.screen == Screen::Edit {
            root = root.child(self.output(cx))
        }
        root
    }
}
