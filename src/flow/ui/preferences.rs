use super::*;
use crate::{
    shelf::file_size,
    ui::components::{
        button::secondary,
        form::{divider, field_row, section},
        slider::percent_slider,
    },
};
use ocr::models::{CATALOG, Languages, Manager, Model as Language, Status};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Group {
    Images,
    Pdf,
    Documents,
    Video,
    Ocr,
    Privacy,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Entry {
    Search,
    Amount,
}
impl FieldKey for Entry {
    fn numeric(self) -> bool {
        self == Self::Amount
    }
    fn left_aligned(self) -> bool {
        self == Self::Search
    }
}
pub(crate) struct Draft {
    group: Group,
    tool: Tool,
    amount: Editor,
    filter: Editor,
    pending: Option<(Tool, Options)>,
    video_tool: video::Tool,
    runtime: Option<std::result::Result<&'static video::Runtime, String>>,
    note: Option<&'static str>,
    _subscription: gpui::Subscription,
}
pub(crate) type Tools = TextForm<Draft, Entry>;

pub(super) fn display(m: &Language) -> String {
    match m.id {
        "eng" => tr("ocr-en"),
        "deu" => tr("ocr-de"),
        "fas" => tr("ocr-fa"),
        _ => m.name.into(),
    }
}
pub(super) fn matches_language(model: &Language, query: &str) -> bool {
    query.is_empty()
        || format!(
            "{} {} {} {}",
            display(model),
            model.id,
            model.locale,
            model.name
        )
        .to_lowercase()
        .contains(query)
}

pub(super) fn installed(i: usize, cx: &App) -> bool {
    cx.try_global::<Manager>().map_or(i < 3, |m| {
        m.display_status(CATALOG[i].id) == Status::Installed
    })
}

pub(super) fn language_controls<T: 'static>(
    selected: Languages,
    query: &str,
    cx: &Context<T>,
    set: fn(&mut T, Languages, &mut Context<T>),
) -> form::ControlGroup {
    let mut counted = 0;
    let mut total = 0;
    let mut next = Languages::default();
    let mut has_unselected = false;
    for (i, m) in CATALOG.iter().enumerate() {
        if installed(i, cx) {
            total += 1;
            let on = selected.contains(m.id);
            counted += usize::from(on);
            if on || matches_language(m, query) {
                next.toggle(m.id);
                has_unselected |= !on;
            }
        }
    }
    form::Selection::new(counted, total)
        .filtered((!query.is_empty()).then_some(has_unselected))
        .with_hidden(!selected.empty())
        .controls("bulk-languages", cx, move |v, all, cx| {
            set(v, if all { next } else { Languages::default() }, cx)
        })
}

impl Fields<Entry> for Tools {
    fn editor(&self, k: Entry) -> &Editor {
        match k {
            Entry::Amount => &self.amount,
            Entry::Search => &self.filter,
        }
    }
    fn editor_mut(&mut self, k: Entry) -> &mut Editor {
        match k {
            Entry::Amount => &mut self.amount,
            Entry::Search => &mut self.filter,
        }
    }
    fn focus_order(&self, _: &App) -> Vec<Entry> {
        match self.group {
            Group::Ocr | Group::Privacy => vec![Entry::Search],
            Group::Pdf | Group::Images if matches!(self.tool, Images | Combine | Resize) => {
                vec![Entry::Amount]
            }
            _ => vec![],
        }
    }
    fn escape(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.field = None;
        cx.notify()
    }
    fn submit(&mut self, _: Entry, w: &mut Window, cx: &mut Context<Self>) {
        self.escape(w, cx)
    }
    fn editing_disabled(&self) -> bool {
        false
    }
    fn on_edit(&mut self, cx: &mut Context<Self>) {
        if self.group == Group::Privacy {
            let marker = self.filter.to_string();
            let mut next = cx.global::<Store>().library.privacy.clone();
            next.marker = marker;
            self.note = if !next.valid() {
                Some("red-invalid")
            } else if cx
                .global_mut::<Store>()
                .update(|lib| lib.privacy = next)
                .is_err()
            {
                Some("flow-store-error")
            } else {
                None
            };
            return;
        }
        if self.field == Some(Entry::Amount) {
            let mut o = self.current(cx);
            let value = number(&self.amount).parse().unwrap_or(u32::MAX);
            if self.tool == Resize {
                o.limit = value
            } else {
                o.margin = value
            }
            self.save(Some(o), cx)
        }
        cx.notify()
    }
}
impl Tools {
    pub(crate) fn settings(group: Group, cx: &mut Context<Self>) -> Self {
        if group == Group::Video
            && let Some(guard) = crate::updates::work(cx)
        {
            let task = cx.background_spawn(async move {
                let _guard = guard;
                video::Runtime::get()
            });
            cx.spawn(async move |weak, cx| {
                let runtime = task.await;
                let _ = weak.update(cx, |v, cx| {
                    v.runtime = Some(runtime);
                    cx.notify()
                });
            })
            .detach();
        }
        let tool = match group {
            Group::Images => Resize,
            Group::Pdf => Images,
            Group::Documents => Markdown,
            _ => Extract,
        };
        let mut v = Self::new(
            Draft {
                group,
                tool,
                amount: Editor::default(),
                filter: if group == Group::Privacy {
                    cx.global::<Store>().library.privacy.marker.clone().into()
                } else {
                    Editor::default()
                },
                pending: None,
                note: None,
                runtime: None,
                video_tool: video::Tool::Convert,
                _subscription: cx.observe_global::<Store>(|v, cx| {
                    v.sync(cx);
                    cx.notify()
                }),
            },
            cx,
        );
        v.sync(cx);
        v
    }

    fn sync(&mut self, cx: &App) {
        let o = self.current(cx);
        let value = if self.tool == Resize {
            o.limit
        } else {
            o.margin
        };
        if self.field != Some(Entry::Amount) && self.amount.to_string() != value.to_string() {
            self.amount = value.to_string().into()
        }
    }
    fn current(&self, cx: &App) -> Options {
        self.pending
            .filter(|(tool, _)| *tool == self.tool)
            .map_or_else(
                || effective_defaults(&Defaults::default(), cx).get(self.tool),
                |(_, o)| o,
            )
    }
    fn save(&mut self, next: Option<Options>, cx: &mut Context<Self>) {
        let tool = self.tool;
        if let Some(o) = next
            && let Err(reason) = Step::new(tool, o).validate_options()
        {
            if matches!(reason, "ocr-language" | "quick-select-tags") {
                self.pending = Some((tool, o));
            }
            self.note = Some(reason);
            cx.notify();
            return;
        }
        self.pending = None;
        let language_change =
            next.is_none_or(|o| o.ocr.languages != self.current(cx).ocr.languages);
        self.note = save_default(tool, next, language_change, cx).err();
        self.sync(cx);
        cx.notify();
    }
    fn change(&mut self, cx: &mut Context<Self>, apply: impl FnOnce(&mut Options)) {
        let mut value = self.current(cx);
        apply(&mut value);
        self.save(Some(value), cx)
    }
    fn setting<T: Copy + PartialEq + 'static>(
        &self,
        key: &'static str,
        current: T,
        choices: &'static [(T, &'static str)],
        cx: &Context<Self>,
        set: fn(&mut Options, T),
    ) -> Div {
        let weak = cx.weak_entity();
        field_row(key).child(self.pickers.select(key, current, choices, move |t, cx| {
            let _ = weak.update(cx, |v, cx| v.change(cx, |o| set(o, t)));
        }))
    }
    fn defaults_page(&self, cx: &Context<Self>) -> Div {
        let choices: &'static [_] = if self.group == Group::Images {
            &[
                (Resize, "flow-resize"),
                (Convert, "flow-convert"),
                (Compress, "flow-compress"),
                (Strip, "flow-strip"),
            ]
        } else {
            &[(Images, "flow-images"), (Combine, "flow-combine")]
        };
        let weak = cx.weak_entity();
        let tools = self
            .pickers
            .select("pref-tool", self.tool, choices, move |tool, cx| {
                let _ = weak.update(cx, |v, cx| {
                    v.tool = tool;
                    v.note = None;
                    v.field = None;
                    v.sync(cx);
                    cx.notify()
                });
            });
        let mut page = form::stack().child(section().child(field_row("pref-tool").child(tools)));
        let o = self.current(cx);
        let matte = || {
            self.setting("flow-matte", o.black, &quick::COLORS, cx, |o, v| {
                o.black = v
            })
        };
        let amount =
            |key| field_row(key).child(div().w(px(100.)).child(self.input(key, Entry::Amount, cx)));
        let mut group = section();
        match self.tool {
            Images | Combine => {
                group = group
                    .child(self.setting("flow-size", o.page, &quick::PAGES, cx, |o, v| o.page = v))
                    .when(o.page != Page::Auto, |g| {
                        g.child(divider()).child(self.setting(
                            "flow-fit",
                            o.fit,
                            &quick::FITS,
                            cx,
                            |o, v| o.fit = v,
                        ))
                    })
                    .child(divider())
                    .child(amount("flow-margin"))
                    .child(divider())
                    .child(matte());
                page = page.child(group).child(form::small(tr("pref-pdf-note")));
            }
            Strip => {
                page = page.child(form::metadata_checklist(
                    o.metadata.0,
                    cx,
                    |v, values, cx| v.change(cx, |o| o.metadata.0 = values),
                ))
            }
            _ => {
                if self.tool == Resize {
                    group = group
                        .child(
                            self.setting("quick-axis", o.axis, &quick::AXES, cx, |o, v| o.axis = v),
                        )
                        .child(divider())
                        .child(amount("pref-pixels"))
                        .child(divider())
                        .child(form::toggle_row("flow-upscale", o.upscale, cx, |v, cx| {
                            v.change(cx, |o| o.upscale ^= true)
                        }))
                        .child(divider())
                } else if self.tool == Convert {
                    group = group
                        .child(self.setting(
                            "flow-format",
                            o.format,
                            &quick::FORMATS,
                            cx,
                            |o, v| o.format = v,
                        ))
                        .child(divider());
                    if o.format == Format::Jpeg {
                        group = group.child(matte()).child(divider())
                    }
                }
                if self.tool != Convert || o.format == Format::Jpeg {
                    group = group.child(field_row("flow-quality").child(percent_slider(
                        "flow-quality",
                        o.quality,
                        cx.listener(|v, q: &u8, _, cx| v.change(cx, |o| o.quality = *q)),
                    )));
                }
                if self.tool == Compress || (self.tool == Convert && o.format == Format::Png) {
                    group = group
                        .when(self.tool == Compress, |g| g.child(divider()))
                        .child(
                            self.setting("quick-png", o.best, &quick::PNG, cx, |o, v| o.best = v),
                        );
                }
                if self.tool == Convert && o.format == Format::Webp {
                    group = group.child(form::small(tr("flow-webp-note")))
                }
                page = page.child(group)
            }
        }
        page.child(self.reset(cx))
    }
    fn reset(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        action("flow-reset", false, cx, |v, _, cx| {
            v.field = None;
            v.save(None, cx)
        })
    }
    pub(in crate::flow) fn select_video(&mut self, tool: video::Tool, cx: &mut Context<Self>) {
        self.video_tool = tool;
        self.note = None;
        cx.notify()
    }
    pub(in crate::flow) fn save_video(&mut self, value: video::Encoding, cx: &mut Context<Self>) {
        let tool = self.video_tool;
        self.note = if !value.valid(tool) {
            Some("video-invalid")
        } else {
            cx.global_mut::<Store>()
                .update(|lib| lib.video.set_encoding(tool, value))
                .err()
                .map(|_| "flow-store-error")
        };
        cx.notify()
    }
    fn video_page(&self, cx: &Context<Self>) -> Div {
        use video::Tool::{Compress, Convert};
        let lib = &cx.global::<Store>().library.video;
        let tool = self.video_tool;
        let weak = cx.weak_entity();
        let tools = self.pickers.select(
            "pref-tool",
            tool,
            &[(Convert, "video-convert"), (Compress, "video-compress")],
            move |t, cx| {
                let _ = weak.update(cx, |v, cx| v.select_video(t, cx));
            },
        );
        let mut page = form::stack().child(section().child(field_row("pref-tool").child(tools)));
        let Some(runtime) = self.runtime.as_ref() else {
            return page.child(form::small(tr("pref-runtime") + " …"));
        };
        let rt = runtime.as_ref().ok().copied();
        let value = lib.encoding(tool).unwrap();
        page = page
            .child(video::ui::encoding_controls(
                value,
                rt,
                &self.pickers,
                cx,
                Self::save_video,
            ))
            .child(action("flow-reset", false, cx, |v, _, cx| {
                v.save_video(video::Encoding::factory(v.video_tool), cx)
            }));
        let state = tr(if rt.is_some() {
            "pref-ready"
        } else {
            "pref-unavailable"
        });
        let mut list = section().child(field_row("pref-runtime").child(small(state)));
        for name in lib.names() {
            list = list.child(divider()).child(label(name.to_owned()))
        }
        page.child(list).child(form::small(tr("pref-preset-note")))
    }
}

impl Render for Tools {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.group {
            Group::Privacy => {
                let prefs = &cx.global::<Store>().library.privacy;
                form::stack()
                    .child(form::hint(tr("red-review-note")))
                    .child(label(tr("red-categories")))
                    .child(form::checklist(
                        "red-defaults",
                        redact::CATEGORIES,
                        prefs.enabled,
                        cx,
                        |v, next, cx| {
                            if cx
                                .global_mut::<Store>()
                                .update(|lib| lib.privacy.enabled = next)
                                .is_err()
                            {
                                v.note = Some("flow-store-error")
                            }
                            cx.notify()
                        },
                    ))
                    .child(section().child(
                        field_row("red-marker").child(div().w(px(160.)).child(self.input(
                            "red-marker",
                            Entry::Search,
                            cx,
                        ))),
                    ))
                    .child(form::hint(tr("red-marker-note")))
                    .child(form::hint(tr("red-policy")))
                    .child(form::hint(tr("red-models")))
            }
            Group::Video => self.video_page(cx),
            Group::Ocr => self.languages_page(cx),
            Group::Documents => {
                let d = self.current(cx).markdown;
                form::stack()
                    .child(
                        section()
                            .child(self.setting("md-mode", d.mode, &quick::MODES, cx, |o, t| {
                                o.markdown.mode = t
                            }))
                            .child(divider())
                            .child(
                                self.setting("md-sheets", d.all, &quick::SHEETS, cx, |o, t| {
                                    o.markdown.all = t
                                }),
                            ),
                    )
                    .child(form::hint(tr("md-language-note")))
                    .child(self.reset(cx))
            }
            _ => self.defaults_page(cx),
        };
        self.pickers
            .scope(form::stack())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .when_some(
                self.note.or_else(|| {
                    cx.global::<Store>()
                        .unreadable
                        .then_some("flow-store-error")
                }),
                |r, n| r.child(form::validation(tr(n))),
            )
            .child(body)
    }
}
pub(super) fn save_default(
    tool: Tool,
    next: Option<Options>,
    language_change: bool,
    cx: &mut App,
) -> std::result::Result<(), &'static str> {
    cx.global_mut::<Store>()
        .update(|lib| {
            lib.defaults.set(tool, next);
            if tool == Extract && language_change {
                lib.defaults.set(Searchable, None)
            }
        })
        .map_err(|_| "flow-store-error")
}

fn refresh_until_idle(m: Manager, id: &'static str, cx: &mut App) {
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let active = matches!(m.status(id), Status::Downloading(_) | Status::Pending);
            cx.update(|cx| cx.refresh_windows());
            if !active {
                break;
            }
        }
    })
    .detach();
}

pub(super) fn start_install(
    model: &'static Language,
    cx: &mut App,
) -> Option<ocr::models::Cancellation> {
    let manager = cx.global::<Manager>().clone();
    let work_guard = crate::updates::work(cx)?;
    let task = manager.begin(model)?;
    let cancel = task.cancellation();
    let on_quit = task.cancellation();
    let worker = crate::flow::spawn_job(
        cx,
        move || on_quit.cancel(),
        move || {
            let _guard = work_guard;
            task.run();
        },
    );
    cx.spawn(async move |_| worker.await).detach();
    refresh_until_idle(manager, model.id, cx);
    Some(cancel)
}

impl Tools {
    fn install(&mut self, model: &'static Language, cx: &mut Context<Self>) {
        if start_install(model, cx).is_some() {
            self.note = None;
        }
    }

    fn remove(&mut self, model: &'static Language, cx: &mut Context<Self>) {
        let manager = cx.global::<Manager>().clone();
        self.note = manager.remove(model).err().map(|_| "model-delete-failed");
        refresh_until_idle(manager, model.id, cx)
    }

    fn confirm(&self, model: &'static Language, w: &mut Window, cx: &mut Context<Self>) {
        let defaults = effective_defaults(&Defaults::default(), cx);
        let mut info = vec![tr("model-effect")];
        if [Extract, Searchable]
            .iter()
            .any(|&t| defaults.get(t).ocr.languages.contains(model.id))
        {
            info.push(tr("model-default"));
        }
        let recipes = cx.global::<Store>().library.dependent_recipes(model.id);
        if !recipes.is_empty() {
            info.push(format!("{} · {}", tr("model-recipes"), recipes.join(", ")))
        }
        let response = crate::ui::components::prompt::ask(
            w,
            gpui::PromptLevel::Warning,
            &format!("{} · {}", tr("model-remove"), display(model)),
            Some(&info.join("\n")),
            &[tr("cancel").as_str(), tr("model-remove").as_str()],
            cx,
        );
        cx.spawn(async move |weak, cx| {
            if matches!(response.await, Ok(1)) {
                let _ = weak.update(cx, |v, cx| v.remove(model, cx));
            }
        })
        .detach()
    }

    fn languages_page(&self, cx: &Context<Self>) -> Div {
        let manager = cx.global::<Manager>();
        let readiness = manager.readiness(cx);
        let o = self.current(cx);
        let selected = o.ocr.languages;
        let mut available = section();
        let query = self.filter.trim().to_lowercase();
        let mut installed =
            section().child(language_controls(selected, &query, cx, |v, next, cx| {
                v.change(cx, |o| o.ocr.languages = next)
            }));
        let mut count = 0;
        for (i, model) in CATALOG.iter().enumerate() {
            if !matches_language(model, &query) {
                continue;
            }
            let name = display(model);
            let id = model.id;
            let state = manager.display_status(id);
            let on = selected.contains(id);
            if state == Status::Installed || on {
                let title = if state == Status::Installed {
                    name.clone()
                } else {
                    format!("{name} · {}", tr("model-missing"))
                };
                let item = form::check_row(("default-language", i), title, on).on_click(
                    cx.listener(move |v, _, _, cx| v.change(cx, |o| o.ocr.languages.toggle(id))),
                );
                installed = installed.child(row().justify_between().child(item).when(
                    state == Status::Installed,
                    |r| {
                        r.child(
                            row()
                                .gap(px(8.))
                                .child(small(file_size(model.bytes)))
                                .child(secondary(("delete-model", i), "model-remove").on_click(
                                    cx.listener(move |v, _, w, cx| v.confirm(model, w, cx)),
                                )),
                        )
                    },
                ));
            }
            if state == Status::Installed {
                continue;
            }
            count += 1;
            let mut line = row().justify_between().min_h(px(36.)).child(label(name));
            let command = match state {
                Status::Pending => row().child(small(tr("model-pending"))),
                Status::Downloading(bytes) => row()
                    .gap(px(8.))
                    .child(small(format!(
                        "{}%",
                        (100 * bytes / model.download).min(100)
                    )))
                    .child(secondary(("cancel-model", i), "cancel").on_click(
                        cx.listener(move |_, _, _, cx| cx.global::<Manager>().cancel(id)),
                    )),
                Status::Failed("model-delete-failed") => row().child(
                    secondary(("retry-remove", i), "model-retry")
                        .on_click(cx.listener(move |v, _, _, cx| v.remove(model, cx))),
                ),
                _ => row()
                    .gap(px(8.))
                    .when(!model.bundled(), |r| {
                        r.child(small(file_size(model.download)))
                    })
                    .when(readiness == Some(true) && !manager.error, |r| {
                        r.child(
                            secondary(
                                ("install-model", i),
                                if matches!(state, Status::Failed(_)) {
                                    "model-retry"
                                } else if manager.removed(id) {
                                    "model-reinstall"
                                } else {
                                    "model-install"
                                },
                            )
                            .on_click(cx.listener(move |v, _, _, cx| v.install(model, cx))),
                        )
                    }),
            };
            line = line.child(command);
            available = available.child(line);
            if let Status::Failed(key) = state {
                available = available.child(form::validation(tr(key)))
            }
        }
        let engine = match readiness {
            Some(true) => "pref-ready",
            Some(false) => "ocr-runtime",
            None => "flow-scan",
        };
        form::stack()
            .child(
                row()
                    .justify_between()
                    .child(small(format!("OCR · {}", tr(engine))))
                    .child(self.reset(cx)),
            )
            .when(manager.error, |r| {
                r.child(form::validation(tr("flow-store-error")))
            })
            .when(manager.installed().next().is_none(), |r| {
                r.child(form::validation(tr("model-none")))
            })
            .child(
                field_row("model-search").child(div().w(px(200.)).child(self.input(
                    "model-search",
                    Entry::Search,
                    cx,
                ))),
            )
            .child(label(tr("model-defaults")))
            .child(installed)
            .child(
                section().child(form::toggle_row("ocr-force", o.ocr.force, cx, |v, cx| {
                    v.change(cx, |o| o.ocr.force ^= true)
                })),
            )
            .child(form::small(tr("model-note")))
            .child(label(tr("model-available")))
            .when(count > 0, |r| r.child(available))
            .when(count == 0, |r| r.child(small(tr("model-no-matches"))))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ShelfAction;

    fn panel(
        tool: Tool,
        shelf: Option<Options>,
        cx: &mut gpui::TestAppContext,
    ) -> gpui::Entity<Panel> {
        let h = cx.add_window(ShelfWindow::new);
        h.update(cx, |v, w, cx| {
            v.shelf
                .add(&[Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/en.png")]);
            v.media.set(tool, shelf);
            v.perform(ShelfAction::Flow(Some(tool)), w, cx);
        })
        .unwrap();
        cx.run_until_parked();
        h.update(cx, |v, _, _| v.panel::<Panel>()).unwrap()
    }
    #[gpui::test]
    fn markdown_inherits_only_unedited_fields_and_freezes_run(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| install(cx, dir.path().join("flows.json")));
        let settings = cx.new(|cx| Tools::settings(Group::Documents, cx));
        let form = panel(Markdown, None, cx);
        let mut override_options = Options::default();
        override_options.markdown.mode = markdown::Mode::Force;
        let shelf = panel(Markdown, Some(override_options), cx);
        let recipe = panel(Markdown, None, cx);
        recipe.update(cx, |v, _| {
            let stored = v.plan.recipe();
            v.load_recipe(&stored)
        });
        let job = form.update(cx, |v, _| {
            let id = v.step().id;
            v.document_edits.entry(id).or_default().mode = true;
            v.step_mut().options.markdown.mode = markdown::Mode::Off;
            v.job()
        });
        settings.update(cx, |v, cx| v.change(cx, |o| o.markdown.all = true));
        cx.run_until_parked();
        let now = form.read_with(cx, |v, _| v.step().options.markdown);
        assert!(now.all && now.mode == markdown::Mode::Off);
        assert_eq!(
            shelf.read_with(cx, |v, _| v.step().options.markdown),
            override_options.markdown
        );
        assert_eq!(
            recipe.read_with(cx, |v, _| v.step().options.markdown),
            markdown::Settings::default()
        );
        assert!(!job.plan.steps[0].options.markdown.all);
        form.update(cx, |v, _| v.screen = Screen::Run);
        settings.update(cx, |v, cx| v.change(cx, |o| o.markdown.all = false));
        cx.run_until_parked();
        form.update(cx, |v, _| v.screen = Screen::Done);
        assert_eq!(
            form.read_with(cx, |v, _| v.job().plan.steps[0].options.markdown),
            now
        );
    }
    #[cfg(debug_assertions)]
    #[gpui::test]
    fn first_run_save_updates_the_real_settings_and_quick_steps(cx: &mut gpui::TestAppContext) {
        if std::env::var_os("RD_OCR_TEST").is_none() {
            return;
        }
        use crate::onboarding::Entry;
        let temp = tempfile::tempdir().unwrap();
        cx.update(|cx| crate::settings::profile::install(temp.path(), "en", cx));
        let settings = cx.new(|cx| Tools::settings(Group::Ocr, cx));
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        owner.update_in(w, |v, w, cx| v.open_tour(Entry::Setup, w, cx));
        w.run_until_parked();
        form::click(w, "setup-deu");
        settings.update(w, |v, cx| {
            v.change(cx, |o| o.ocr.languages = Languages::preferred("fa"))
        });
        w.run_until_parked();
        form::click(w, "setup-save");
        assert_eq!(
            settings.read_with(w, |v, cx| v.current(cx).ocr.languages),
            Languages::preferred("fa")
        );
        assert!(w.debug_bounds("setup-save").is_some());
        form::click(w, "setup-save");
        let mut both = Languages::preferred("en");
        both.toggle("deu");
        assert_eq!(
            settings.read_with(w, |v, cx| v.current(cx).ocr.languages),
            both
        );
        w.update(|_, cx| {
            install(cx, temp.path().join("flows.json"));
            let inherited = effective_defaults(&Defaults::default(), cx);
            for t in [Extract, Searchable, Word, Markdown] {
                assert_eq!(inherited.get(t).ocr.languages, both);
            }
        });
        let quick = panel(Extract, None, cx);
        assert_eq!(
            quick.read_with(cx, |v, _| v.step().options.ocr.languages),
            both
        );
    }

    #[gpui::test]
    fn live_defaults_reach_idle_windows_and_preserve_explicit_steps_and_jobs(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("flows.json");
        cx.update(|cx| install(cx, path.clone()));
        let settings = cx.new(|cx| Tools::settings(Group::Images, cx));
        let inherited = panel(Resize, None, cx);
        let another = panel(Resize, None, cx);
        let manual = panel(Resize, None, cx);
        let recipe = panel(Resize, None, cx);
        let shelf = panel(
            Resize,
            Some(Options {
                limit: 777,
                ..Default::default()
            }),
            cx,
        );
        manual.update(cx, |v, _| v.options_mut().limit = 333);
        recipe.update(cx, |v, _| {
            v.plan.steps[0].options.limit = 444;
            let stored = v.plan.recipe();
            v.load_recipe(&stored)
        });
        let job = inherited.read_with(cx, |v, _| v.job());
        settings.update(cx, |v, cx| v.change(cx, |o| o.limit = 512));
        cx.run_until_parked();
        for p in [inherited, another] {
            p.read_with(cx, |v, _| {
                assert_eq!(v.step().options.limit, 512);
                assert_eq!(v.fields[1].to_string(), "512");
            });
        }
        for (p, limit) in [(manual, 333), (recipe, 444), (shelf, 777)] {
            assert_eq!(p.read_with(cx, |v, _| v.step().options.limit), limit)
        }
        assert_eq!(job.plan.steps[0].options.limit, Options::default().limit);
        let pdf = panel(Images, None, cx);
        settings.update(cx, |v, cx| {
            v.tool = Images;
            v.change(cx, |o| {
                o.page = Page::Letter;
                o.black = true;
                o.margin = 27;
                o.fit = Fit::Cover
            });
            v.change(cx, |o| o.margin = 251);
            assert_eq!(v.note, Some("flow-margin-error"));
            v.tool = Resize;
            v.save(None, cx);
        });
        cx.run_until_parked();
        let next = Store::open(path);
        assert!(!next.library.defaults.custom(Resize));
        let doc = pdf.read_with(cx, |v, _| v.step().options);
        assert_eq!(doc, next.library.defaults.get(Images));
        assert_eq!(
            (doc.page, doc.black, doc.margin, doc.fit),
            (Page::Letter, true, 27, Fit::Cover)
        );
    }

    #[gpui::test]
    fn locale_only_seeds_a_new_profile_and_missing_recipe_model_blocks_apply(
        cx: &mut gpui::TestAppContext,
    ) {
        if std::env::var_os("RD_OCR_TEST").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("flows.json");
        let de = ocr::models::Languages::preferred("de-AT");
        let fa = ocr::models::Languages::preferred("fa-IR");
        cx.update(|cx| {
            install(cx, file.clone());
            install_models(cx, dir.path(), true, "de-AT");
            assert_eq!(cx.global::<Store>().library.languages, Some(de));
            install(cx, file.clone());
            install_models(cx, dir.path(), true, "fa-IR");
            assert_eq!(cx.global::<Store>().library.languages, Some(de));
        });
        let quick = panel(Extract, None, cx);
        let explicit = panel(Extract, None, cx);
        explicit.update(cx, |v, cx| {
            let recipe = v.plan.recipe();
            cx.global_mut::<Store>()
                .update(|l| {
                    l.recipes.insert("scan".into(), recipe.clone());
                })
                .unwrap();
            v.load_recipe(&recipe);
        });
        let settings = cx.new(|cx| Tools::settings(Group::Ocr, cx));
        settings.update(cx, |v, cx| v.change(cx, |o| o.ocr.languages = fa));
        cx.run_until_parked();
        quick.read_with(cx, |v, cx| {
            assert_eq!(v.step().options.ocr.languages, fa);
            assert_eq!(v.defaults(cx).get(Searchable).ocr.languages, fa);
        });
        explicit.read_with(cx, |v, cx| {
            assert_eq!(v.step().options.ocr.languages, de);
            assert!(v.model_problem(cx).is_none());
            cx.global::<Manager>().remove(&CATALOG[1]).unwrap();
            assert_eq!(v.model_problem(cx), Some("ocr-language-missing"));
        });
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let legacy = json
            .to_string()
            .replace(r#"["deu"]"#, "[false,true,false]")
            .replace(r#"["fas"]"#, "[false,false,true]");
        assert!(legacy.contains("[false,true,false]"));
        std::fs::write(&file, legacy).unwrap();
        let old = Store::open(file);
        assert!(!old.unreadable);
        assert_eq!(old.library.dependent_recipes("deu"), ["scan"]);
        assert_eq!(old.library.defaults.get(Extract).ocr.languages, fa);
        assert_eq!(old.library.languages, Some(de));
    }

    #[gpui::test]
    fn edit_after_results_refreshes_inherited_steps_but_retry_keeps_snapshot(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| install(cx, dir.path().join("flows.json")));
        let settings = cx.new(|cx| Tools::settings(Group::Images, cx));
        let p = panel(Resize, None, cx);
        let job = p.update(cx, |v, cx| {
            v.mode = Mode::Flow;
            v.add(Resize, cx);
            v.options_mut().limit = 333;
            v.edit(0, cx);
            v.go(Screen::Run, cx);
            v.job()
        });
        for (page, limit) in [(Screen::Run, 640), (Screen::Done, 512)] {
            p.update(cx, |v, cx| v.go(page, cx));
            settings.update(cx, |v, cx| v.change(cx, |o| o.limit = limit));
            cx.run_until_parked();
            assert_eq!(
                p.read_with(cx, |v, _| v.job().plan.steps[0].options.limit),
                1280
            );
        }
        p.update(cx, |v, cx| {
            v.edit(0, cx);
            assert_eq!(v.fields[1].to_string(), "512");
            let next = v.job();
            assert_eq!(next.plan.steps[0].options.limit, 512);
            assert_eq!(next.plan.steps[1].options.limit, 333);
            assert_eq!(job.plan.steps[0].options.limit, 1280);
        })
    }

    #[gpui::test]
    fn empty_startup_seeds_locale_once_in_real_profile_order(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        let _lock = crate::app::lock_instance(dir.path()).unwrap().unwrap();
        cx.update(|cx| crate::app::install_profile(dir.path(), "de-AT", cx));
        let de = ocr::models::Languages::preferred("de-AT");
        let p = panel(Extract, None, cx);
        assert_eq!(p.read_with(cx, |v, _| v.step().options.ocr.languages), de);
        let saved = Store::open(dir.path().join("flows.json"));
        assert_eq!(saved.library.languages, Some(de));
        cx.update(|cx| crate::app::install_profile(dir.path(), "fa-IR", cx));
        let second = panel(Searchable, None, cx);
        assert_eq!(
            second.read_with(cx, |v, cx| v.defaults(cx).get(Searchable).ocr.languages),
            de
        );
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn bulk_language_filter_and_temporary_settings(cx: &mut gpui::TestAppContext) {
        if std::env::var_os("RD_OCR_TEST").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("flows.json");
        cx.update(|cx| {
            install(cx, file.clone());
            install_models(cx, dir.path(), true, "en-US");
        });
        let (settings, w) = cx.add_window_view(|_, cx| Tools::settings(Group::Ocr, cx));
        w.run_until_parked();
        let active = |w: &mut gpui::VisualTestContext| {
            settings.read_with(w, |v, cx| v.current(cx).ocr.languages)
        };
        let installed = |w: &mut gpui::VisualTestContext| {
            w.update(|_, cx| {
                cx.global::<Manager>()
                    .installed()
                    .map(|m| m.id)
                    .collect::<Vec<_>>()
            })
        };
        let initial = installed(w);
        assert_eq!(initial.len(), 3);
        form::click(w, "bulk-select");
        let all = active(w);
        assert_eq!(all.ids().collect::<Vec<_>>(), initial);
        settings.update(w, |v, cx| {
            v.filter = "deu".to_string().into();
            cx.notify()
        });
        w.run_until_parked();
        form::click(w, "bulk-clear");
        settings.update(w, |v, cx| {
            v.sync(cx);
            cx.notify()
        });
        w.run_until_parked();
        assert!(active(w).empty());
        assert_eq!(
            Store::open(file.clone())
                .library
                .defaults
                .get(Extract)
                .ocr
                .languages,
            all
        );
        form::click(w, "bulk-results");
        assert_eq!(active(w), Languages::preferred("de"));
        assert_eq!(
            Store::open(file)
                .library
                .defaults
                .get(Extract)
                .ocr
                .languages,
            active(w)
        );
        settings.update(w, |v, cx| {
            v.filter = "fas".to_string().into();
            cx.notify()
        });
        w.run_until_parked();
        form::click(w, "bulk-results");
        assert_eq!(active(w).ids().count(), 2);
        assert!(active(w).contains("fas") && active(w).contains("deu"));
        form::click(w, "bulk-clear");
        assert!(active(w).empty());
        assert_eq!(installed(w), initial);
    }

    #[gpui::test]
    fn bulk_empty_metadata_remains_a_draft(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("flows.json");
        cx.update(|cx| install(cx, file.clone()));
        let settings = cx.new(|cx| Tools::settings(Group::Images, cx));
        settings.update(cx, |v, cx| {
            v.tool = Strip;
            v.change(cx, |o| o.metadata.0 = [false; 8]);
            v.sync(cx);
            assert!(v.current(cx).metadata.empty());
            assert!(
                !cx.global::<Store>()
                    .library
                    .defaults
                    .get(Strip)
                    .metadata
                    .empty()
            );
            v.change(cx, |o| o.metadata.0[1] = true);
            assert_eq!(
                v.current(cx).metadata.0,
                [false, true, false, false, false, false, false, false]
            );
        });
    }
}
