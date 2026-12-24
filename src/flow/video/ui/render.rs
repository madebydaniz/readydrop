use super::*;
fn describe(i: &Info) -> String {
    let (w, h) = i.dims();
    let v = i.video();
    format!(
        "{w}×{h} · {} · {} · {:.2} s · {} B\n{} · ↝ {} · {} / {}",
        v.codec_name,
        i.container.ext(),
        i.seconds,
        i.bytes,
        v.avg_frame_rate,
        format_args!("{} ♫ · {} CC", i.count("audio"), i.count("subtitle")),
        v.color_primaries,
        v.color_transfer
    )
}
fn update(cx: &mut App, f: impl FnOnce(&mut Library)) -> Option<String> {
    if cx
        .global_mut::<Store>()
        .update(|store| f(&mut store.video))
        .is_err()
    {
        return Some("flow-store-error".into());
    }
    if cx.try_global::<auto::Queue>().is_some() {
        let lib = cx.global::<Store>().library.video.clone();
        cx.global_mut::<auto::Queue>().reconcile(&lib)
    }
    None
}
impl Panel {
    fn tools_list(&self, cx: &Context<Self>) -> Div {
        let mut group = card();
        for tool in Tool::ALL {
            if self.choices(self.rt.unwrap(), tool) {
                group = group.child(
                    row()
                        .id(tool.label())
                        .min_h(px(32.))
                        .cursor_pointer()
                        .hover(|s| s.bg(gpui::rgba(0x88888821)))
                        .child(label(tr(tool.label())))
                        .child("›")
                        .on_click(cx.listener(move |v, _, _, cx| v.add(tool, cx))),
                )
            }
        }
        group
    }
    fn library(&self, cx: &Context<Self>) -> Div {
        let mut body =
            form::stack().child(row().child(action("video-create", true, cx, |v, _, cx| {
                v.inherited.clear();
                v.plan.steps.clear();
                v.show(Page::Tools, cx)
            })));
        let lib = &cx.global::<Store>().library.video;
        if lib.presets.is_empty() {
            return body.child(hint(tr("video-auto-note")));
        }
        body = body.child(hint(tr("video-auto-note")));
        for (n, (name, steps)) in lib.presets.iter().enumerate() {
            let automatic = steps.automatic();
            let steps = steps.clone();
            let key = name.clone();
            let shelf = lib.shelf.as_ref() == Some(name);
            let watch = lib.folder.as_ref().filter(|(k, _)| k == name);
            let mut group = card().child(row().child(label(name.clone()).truncate()).child(
                secondary(("use", n), "video-use").on_click(cx.listener(move |v, _, _, cx| {
                    v.load_preset(&steps);
                    v.edit(0, cx)
                })),
            ));
            let enabled = watch.is_some();
            if automatic {
                group = group.child(
                    form::check_row(("auto", n), tr("video-auto-shelf"), shelf).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.note = update(cx, |l| l.shelf = (!shelf).then(|| key.clone()));
                            cx.notify()
                        }),
                    ),
                );
                let key = name.clone();

                group = group.child(
                    form::check_row(("folder", n), tr("video-auto-folder"), enabled).on_click(
                        cx.listener(move |v, _, w, cx| {
                            if enabled {
                                v.note = update(cx, |l| l.folder = None);
                                cx.notify();
                                return;
                            }
                            let pick = crate::transfer::choose_folder(w, cx, "video-auto-folder");
                            let name = key.clone();
                            cx.spawn(async move |this, cx| {
                                let choice = pick.await;
                                let _ = this.update(cx, |v, cx| {
                                    match choice {
                                        Ok(Some(path)) => {
                                            v.note = update(cx, |l| l.folder = Some((name, path)))
                                        }
                                        Err(e) => v.note = Some(e),
                                        _ => (),
                                    }
                                    cx.notify()
                                });
                            })
                            .detach()
                        }),
                    ),
                );
            } else {
                group = group.child(hint(tr("flow-rebind")));
            }
            if let Some((_, folder)) = watch {
                group = group.child(hint(folder.display().to_string()))
            }
            let key = name.clone();
            group = group.child(
                row().child(
                    secondary(("remove", n), "video-delete").on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.note = update(cx, |l| {
                                l.presets.remove(&key);
                                if shelf {
                                    l.shelf = None
                                }
                                if enabled {
                                    l.folder = None
                                }
                            });
                            cx.notify()
                        },
                    )),
                ),
            );
            body = body.child(group)
        }
        if let Some(q) = cx.try_global::<auto::Queue>() {
            if q.busy() {
                body = body.child(row().child(small(progress(&q.progress))).child(action(
                    "flow-cancel",
                    false,
                    cx,
                    |_, _, cx| cx.global::<auto::Queue>().progress.stop(),
                )))
            }
            if let Some((path, error)) = &q.last {
                body = body.child(hint(format!(
                    "{} · {}",
                    path.display(),
                    error
                        .as_deref()
                        .map(message)
                        .unwrap_or_else(|| tr("quick-ok"))
                )))
            }
        }
        body
    }
    fn edit_page(&self, cx: &Context<Self>) -> Div {
        let mut body = form::stack();
        if !self.quick {
            let mut steps = row().flex_wrap();
            for (i, s) in self.plan.steps.iter().enumerate() {
                steps = steps.child(
                    form::button(
                        ("step", i),
                        s.tool.label(),
                        if i == self.active {
                            form::ButtonStyle::Primary
                        } else {
                            form::ButtonStyle::Normal
                        },
                    )
                    .on_click(cx.listener(move |v, _, _, cx| v.edit(i, cx))),
                )
            }
            body = body.child(steps).child(
                row()
                    .child(small(format!(
                        "{} · {}",
                        tr("flow-inputs"),
                        self.step().inputs.len()
                    )))
                    .child(action("flow-select", false, cx, |v, _, cx| {
                        v.show(Page::Select, cx)
                    })),
            );
        }
        body = body.child(self.settings(cx));
        if !self.quick {
            if self.active + 1 < self.plan.steps.len() {
                body = body.child(toggle_row("video-keep", self.step().keep, cx, |v, cx| {
                    v.change().keep ^= true;
                    cx.notify()
                }))
            }
            let mut tools = row().flex_wrap();
            if self.plan.steps.len() < super::super::super::plan::MAX_STEPS {
                tools = tools.child(action("flow-add", false, cx, |v, _, cx| {
                    v.show(Page::Tools, cx)
                }))
            }
            if self.plan.steps.len() > 1 {
                tools = tools.child(action("video-undo", false, cx, |v, _, cx| {
                    if let Some(removed) = v.plan.steps.pop() {
                        v.inherited.remove(&removed.id);
                    }
                    v.edit(v.plan.steps.len() - 1, cx)
                }))
            }
            body = body.child(tools)
        }
        let show = self.pickers.field(
            "quick-show",
            self.target,
            &quick::PLACES,
            cx,
            |v, target| v.target = target,
        );
        let delivery = section().child(field_row("quick-show").child(show)).when(
            self.target.save_row(false),
            |r| {
                r.child(divider()).child(quick::save_in(
                    self.folder.as_deref(),
                    false,
                    cx,
                    |v, _, cx| {
                        v.folder = None;
                        cx.notify()
                    },
                    Self::choose,
                ))
            },
        );
        body = body.child(delivery);
        if let Err(e) = self.plan.validate() {
            body = body.child(hint(message(&e)));
        }
        body.child(row().child(action("flow-save-as", false, cx, |v, _, cx| {
            v.show(Page::Save, cx)
        })))
    }
    fn inputs_page(&self, cx: &Context<Self>) -> Div {
        let mut body = card();
        let step = self.step();
        let mut group = None;
        let choices = self.plan.choices(self.active, step.tool);
        for (n, item) in choices.iter().enumerate() {
            if group != Some(item.stage) {
                group = Some(item.stage);
                let heading = match item.stage {
                    Some(i) => format!("{} · {}", i + 1, tr(self.plan.steps[i].tool.label())),
                    None => tr("flow-originals"),
                };
                let keys = crate::flow::InputGroup::new(
                    item.key.producer(),
                    choices.iter().map(|c| c.key),
                );
                body = body
                    .child(small(heading))
                    .child(crate::flow::ui::input_controls(
                        n,
                        &step.inputs,
                        keys,
                        cx,
                        |v, keys, all| keys.apply(&mut v.change().inputs, all),
                    ));
            }
            let key = item.key;
            let file = &self.plan.files[item.file].source.path;
            let title = file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            body = body.child(
                form::check_row(("file", n), title, step.inputs.contains(&key)).on_click(
                    cx.listener(move |v, _, _, cx| {
                        v.toggle_input(key);
                        cx.notify()
                    }),
                ),
            );
        }
        body
    }
    fn results(&self, cx: &Context<Self>) -> Div {
        let mut body = form::stack();
        if self.report.iter().any(|r| r.error.is_some()) {
            body = body.child(row().child(action("flow-retry", false, cx, |v, w, cx| {
                v.start(true, w, cx)
            })))
        }
        let mut key = 0usize;
        for (n, r) in self.report.iter().enumerate() {
            let mut item = card().child(
                label(
                    r.source
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                )
                .truncate(),
            );
            if let Some(e) = &r.error {
                item = item.child(hint(message(e)))
            }
            for (index, file) in r.files.iter().enumerate() {
                key += 1;
                let source = r.source.clone();
                let path = file.path.clone();
                let reveal = path.clone();
                item = item
                    .child(divider())
                    .child(
                        small(
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                        )
                        .truncate(),
                    )
                    .child(hint(format!(
                        "{} B → {} B",
                        file.before.bytes, file.after.bytes
                    )))
                    .child(
                        row()
                            .child(secondary(("compare", key), "video-compare").on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.comparison = (n, index);
                                    v.show(Page::Compare, cx);
                                    let after = Source {
                                        content: Default::default(),
                                        path: path.clone(),
                                        reference: Default::default(),
                                        directory: false,
                                    };
                                    v.images(vec![(source.clone(), vec![]), (after, vec![])], cx)
                                }),
                            ))
                            .child(
                                secondary(("show", key), "video-reveal").on_click(cx.listener(
                                    move |_, _, w, cx| {
                                        if let Some(view) = w.root::<ShelfWindow>().flatten() {
                                            view.update(cx, |_, cx| {
                                                ShelfWindow::show_files(vec![reveal.clone()], cx)
                                            })
                                        }
                                    },
                                )),
                            ),
                    );
            }
            body = body.child(item)
        }
        body
    }
    fn compare(&self) -> Div {
        let (n, i) = self.comparison;
        let f = &self.report[n].files[i];
        let mut body = form::stack();
        for (n, key, info) in [(0, "video-before", &f.before), (1, "video-after", &f.after)] {
            let mut group = card().child(label(tr(key))).child(hint(describe(info)));
            if let Some(frame) = self.frames.get(n) {
                group = group.child(frame::picture(&frame.path, 346., 140.))
            }
            body = body.child(group)
        }
        if self.pending {
            body = body.child(form::loading("flow-working"))
        }
        body.child(hint(f.note.clone()))
    }
}
fn progress(p: &Progress) -> String {
    let pct = p.micros.load(Relaxed).saturating_mul(100) / p.duration.load(Relaxed).max(1);
    format!(
        "{} · {} {} · {} {} · {}%",
        p.item.load(Relaxed),
        tr("video-stage"),
        p.stage.load(Relaxed),
        tr("video-attempt"),
        p.attempt.load(Relaxed),
        pct.min(100)
    )
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use Page::*;
        let page = self.page;
        let dark = form::dark(w);
        let title = match page {
            Scan | Tools => "video-tools",
            Library => "video-library",
            Edit => self.step().tool.label(),
            Select => "flow-select",
            Save => "flow-save-as",
            Run => "flow-working",
            Results => "flow-result",
            Compare => "video-compare",
        };
        let submit = match page {
            Edit => Some(form::submit(
                "video-run",
                if self.quick {
                    "quick-apply"
                } else {
                    "flow-run"
                },
                self.valid() && self.choices(self.rt.unwrap(), self.step().tool),
                cx,
                |v, w, cx| v.start(false, w, cx),
            )),
            Save => Some(action("flow-save", true, cx, |v, _, cx| v.save(cx))),
            Select => Some(action("quick-ok", true, cx, Self::back)),
            Run => Some(action("flow-cancel", false, cx, Self::back)),
            Results => Some(action("quick-ok", true, cx, |_, w, cx| {
                if let Some(view) = w.root::<ShelfWindow>().flatten() {
                    view.update(cx, |v, cx| v.restore_shelf(w, cx))
                }
            })),
            _ => None,
        };
        let count = format!(
            "{} · {}",
            tr("flow-inputs"),
            self.plan.steps.get(self.active).map_or_else(
                || self.plan.files.iter().filter(|f| f.selected).count(),
                |s| s
                    .inputs
                    .iter()
                    .filter(|i| !matches!(i, Input::Slot(..)))
                    .count()
            )
        );
        let subtitle = if self.quick && page == Edit {
            form::subtitle_action(count, "quick-change", cx, |v, cx| v.show(Page::Select, cx))
                .into_any_element()
        } else {
            small(count).into_any_element()
        };
        let mut body = match page {
            Scan => {
                if self.note.is_some() {
                    form::stack()
                } else {
                    form::loading("flow-scan")
                }
            }
            Tools => self.tools_list(cx),
            Library => self.library(cx),
            Edit => self.edit_page(cx),
            Select => self.inputs_page(cx),
            Save => card().child(self.val("video-preset", Field::Name, cx)),
            Run => card()
                .child(form::loading("flow-working"))
                .child(small(progress(&self.progress))),
            Results => self.results(cx),
            Compare => self.compare(),
        };
        if let Some(note) = &self.note {
            body = body.child(hint(message(note)))
        }
        if self.plan.files.is_empty() && matches!(page, Edit | Select) {
            body = body.child(hint(tr("video-empty")))
        }
        if self.refresh.is_none()
            && (page == Run || (page == Library && cx.try_global::<auto::Queue>().is_some()))
        {
            let tick = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(if page == Run {
                    180
                } else {
                    850
                }));
            self.refresh = Some(cx.spawn(async move |this, cx| {
                tick.await;
                let _ = this.update(cx, |v, cx| {
                    v.refresh = None;
                    cx.notify()
                });
            }));
        }
        let view = cx.weak_entity();
        let prev = self.height;
        let body = form::measured_body(body, move |h, cx| {
            let h = h.clamp(136., 526.);
            if Some(h) != prev {
                let view = view.clone();
                cx.defer(move |cx| {
                    let _ = view.update(cx, |v, cx| {
                        if v.page == page && v.height != Some(h) {
                            v.height = Some(h);
                            cx.notify()
                        }
                    });
                })
            }
        });
        self.pickers
            .scope(form::inline(&self.focus, dark))
            .on_key_down(cx.listener(Self::key))
            .child(form::header(subtitle, Self::back, title, submit, dark, cx))
            .child(form::scroll("video-body", &self.scroll).child(body))
    }
}
