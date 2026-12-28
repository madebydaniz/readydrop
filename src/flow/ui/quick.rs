use super::*;
use crate::{
    i18n::counted,
    ui::components::form::{divider, field_row, section},
};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::flow) enum Show {
    Current,
    New,
    Manager,
}

use form::TAG_LABELS;

pub(super) const AXES: [(Axis, &str); 3] = [
    (Axis::Long, "quick-long"),
    (Axis::Width, "flow-width"),
    (Axis::Height, "flow-height"),
];
pub(in crate::flow) const PLACES: [(Show, &str); 3] = [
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

impl Show {
    pub(in crate::flow) fn save_row(self, in_place: bool) -> bool {
        self == Show::Manager && !in_place
    }
    pub(in crate::flow) fn delivery(
        self,
        folder: Option<&Path>,
        in_place: bool,
        results: Option<&Path>,
        alternate: bool,
    ) -> job::Delivery {
        use job::Delivery;
        if in_place {
            Delivery::InPlace
        } else if let Some(dir) = folder.filter(|_| self.save_row(false) || alternate) {
            Delivery::Folder(dir.to_owned())
        } else if let Some(results) = results {
            Delivery::Results(results.to_owned())
        } else {
            Delivery::Beside
        }
    }
}
pub(in crate::flow) fn save_in<T: 'static>(
    folder: Option<&Path>,
    document: bool,
    cx: &Context<T>,
    reset: fn(&mut T, &mut Window, &mut Context<T>),
    choose: fn(&mut T, &mut Window, &mut Context<T>),
) -> Div {
    let name = folder
        .map(|p| {
            ltr(p
                .file_name()
                .unwrap_or(p.as_os_str())
                .to_string_lossy()
                .into_owned())
        })
        .unwrap_or_else(|| {
            if document {
                String::new()
            } else {
                tr("quick-beside")
            }
        });
    field_row("quick-save-in")
        .child(
            small(name)
                .flex_1()
                .min_w_0()
                .truncate()
                .text_ellipsis_middle(),
        )
        .when(folder.is_some() && !document, |r| {
            r.child(action("quick-reset", false, cx, reset))
        })
        .child(action("arc-destination", false, cx, choose))
}

pub(super) const FORMATS: [(Format, &str); 3] = [
    (Format::Jpeg, "flow-jpeg"),
    (Format::Png, "flow-png"),
    (Format::Webp, "flow-webp"),
];
pub(super) const PAGES: [(Page, &str); 3] = [
    (Page::Auto, "flow-auto"),
    (Page::A4, "flow-a4"),
    (Page::Letter, "flow-letter"),
];
pub(super) const FITS: [(Fit, &str); 2] =
    [(Fit::Contain, "flow-contain"), (Fit::Cover, "flow-cover")];
pub(super) const COLORS: [(bool, &str); 2] = [(false, "flow-white"), (true, "flow-black")];
pub(super) const PNG: [(bool, &str); 2] = [(false, "flow-fast"), (true, "flow-best")];

impl Panel {
    fn issue(&self) -> Option<&'static str> {
        if matches!(self.step().tool, Searchable | Word | Markdown | Optimize)
            && self.step().inputs.is_empty()
            && let Some((_, reason)) = self.scan_errors().next()
        {
            return Some(reason);
        }
        self.note.or_else(|| {
            self.plan
                .preview()
                .first()
                .and_then(|r| r.as_ref().err())
                .copied()
        })
    }

    pub(super) fn loading_height(
        tool: Tool,
        sources: &[crate::shelf::Source],
        options: Options,
        cx: &App,
    ) -> f32 {
        // Only reserve space while scanning. The actual controls use decoded file types.
        let formats = || {
            sources
                .iter()
                .filter(|f| !f.directory && !f.content.textual())
                .filter_map(|file| {
                    let ext = file.path.extension()?.to_str()?;
                    match ext.to_ascii_lowercase().as_str() {
                        "jpg" | "jpeg" => Some(Format::Jpeg),
                        "png" => Some(Format::Png),
                        "webp" => Some(Format::Webp),
                        _ => None,
                    }
                })
        };
        let rows = |count: usize| 3. + 41. * count as f32;
        let managed = tool.accepts_media(MediaKind::Image)
            && sources
                .iter()
                .any(|s| !s.directory && s.content == crate::content::Kind::Image);
        let delivery =
            rows(1 + usize::from(tool.quick_output(managed) == QuickOutput::CopyOrUpdate));
        let more = 35.;
        let settings = match tool {
            Markdown => {
                let has = |ext: &str| {
                    sources.iter().any(|f| {
                        !f.directory
                            && !f.content.textual()
                            && f.path
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
                    })
                };
                let pdf = has("pdf");
                let excel = has("xlsx");
                let count = usize::from(pdf) + usize::from(excel);
                if count == 0 {
                    form::WIDE_PICKER_EXTRA + 16.
                } else {
                    form::WIDE_PICKER_EXTRA
                        + rows(count)
                        + if excel || (pdf && options.markdown.mode != markdown::Mode::Off) {
                            more
                        } else {
                            0.
                        }
                }
            }
            Resize => rows(2) + 26. + more,
            // PNG and WebP may need the JPEG background control once alpha is decoded.
            Convert if options.format == Format::Jpeg && formats().any(|f| f != Format::Jpeg) => {
                rows(2) + more
            }
            Convert => rows(2),
            Compress => {
                let mut present = [false; FORMATS.len()];
                for format in formats() {
                    present[format as usize] = true;
                }
                rows(present.into_iter().filter(|v| *v).count().max(1))
            }
            Strip => 4. + crate::ui::components::selection::HEIGHT + 34. * TAG_LABELS.len() as f32,
            Combine if formats().next().is_none() => rows(1),
            Images | Combine => rows(2) + more,
            Merge => rows(1),
            Optimize => 32.,
            Extract | Word | Searchable => {
                4. + 25.
                    + crate::ui::components::selection::HEIGHT
                    + (Self::language_rows(options.ocr.languages, cx).count() as f32) * 33.
                    + match tool {
                        Extract => more,
                        Word => 16.,
                        _ => 0.,
                    }
            }
        };
        form::INLINE_CHROME + settings + 10. + delivery
    }

    pub(super) fn fit_body(&self, body: Div, cx: &Context<Self>) -> Div {
        let panel = cx.weak_entity();
        let screen = self.screen;
        let last = self.content_height;
        form::measured_body(body, move |height, cx| {
            let next = height.min(526.);
            if Some(next) != last {
                let panel = panel.clone();
                cx.defer(move |cx| {
                    let _ = panel.update(cx, |v, cx| {
                        if v.screen == screen && v.content_height != Some(next) && v.is_quick() {
                            v.content_height = Some(next);
                            cx.notify();
                        }
                    });
                });
            }
        })
    }

    fn count_label(&self) -> String {
        let step = self.step();
        let n = step.inputs.len();
        if matches!(step.tool, Combine | Extract | Markdown) {
            return format!("{} {n}", tr("flow-inputs"));
        }
        if matches!(step.tool, Merge | Optimize | Word | Searchable) {
            return format!("{n} PDF");
        }
        if n == 1 {
            tr("quick-image")
        } else {
            counted("quick-images", n)
        }
    }

    fn matte(&self) -> bool {
        self.step().options.format == Format::Jpeg
            && self
                .plan
                .files
                .iter()
                .any(|f| f.alpha && self.step().inputs.contains(&f.key))
    }
    pub(super) fn checklist(&self, cx: &Context<Self>) -> Div {
        form::metadata_checklist(self.step().options.metadata.0, cx, |v, values, _| {
            v.options_mut().metadata.0 = values
        })
    }

    fn codecs(&self, cx: &Context<Self>, mut group: Div) -> Div {
        let formats = self.formats();
        if formats.contains(&Format::Jpeg) {
            group = group.child(self.quality_row(cx));
        }
        if formats.contains(&Format::Png) {
            if formats.contains(&Format::Jpeg) {
                group = group.child(divider());
            }
            group = group.child(field_row("quick-png").child(self.pickers.field(
                "quick-png",
                self.step().options.best,
                &PNG,
                cx,
                |v, b| v.options_mut().best = b,
            )));
        }
        if formats.contains(&Format::Webp) {
            if formats.iter().any(|f| *f != Format::Webp) {
                group = group.child(divider());
            }
            group = group.child(row().min_h(px(40.)).child(form::hint(tr("flow-webp-note"))));
        }
        group
    }

    pub(super) fn toggle_language(&mut self, i: usize, cx: &mut Context<Self>) {
        let mut next = self.step().options.ocr.languages;
        next.toggle(ocr::models::CATALOG[i].id);
        self.set_languages(next, cx)
    }
    fn set_languages(&mut self, languages: ocr::models::Languages, cx: &mut Context<Self>) {
        let settings = if self.step().tool == Markdown {
            let id = self.step().id;
            self.document_edits.entry(id).or_default().language = true;
            &mut self.step_mut().options.ocr
        } else {
            &mut self.options_mut().ocr
        };
        settings.languages = languages;
        self.note = None;
        if !languages.empty()
            && cx.try_global::<Store>().is_some()
            && cx
                .global_mut::<Store>()
                .update(|l| l.languages = Some(languages))
                .is_err()
        {
            self.note = Some("flow-store-error")
        }
        cx.notify()
    }

    fn language_rows(
        languages: ocr::models::Languages,
        cx: &App,
    ) -> impl Iterator<Item = (usize, &'static ocr::models::Model)> {
        use ocr::models::*;
        CATALOG
            .iter()
            .enumerate()
            .filter(move |(i, m)| languages.contains(m.id) || preferences::installed(*i, cx))
    }
    pub(super) fn manage(cx: &Context<Self>) -> impl IntoElement + use<> {
        action("model-manage", false, cx, |_, _, cx| {
            crate::settings::preferences::open_ocr(cx)
        })
    }
    pub(super) fn languages(&self, cx: &Context<Self>) -> Div {
        let selected = self.step().options.ocr.languages;
        let mut list = section().child(
            row()
                .justify_between()
                .child(form::hint(tr("ocr-languages")))
                .child(Self::manage(cx)),
        );
        list = list.child(preferences::language_controls(
            selected,
            "",
            cx,
            Self::set_languages,
        ));
        for (i, m) in Self::language_rows(selected, cx) {
            let mut title = preferences::display(m);
            if !preferences::installed(i, cx) {
                title.push_str(&format!(" · {}", tr("model-missing")));
            }
            list = list.child(
                form::check_row(("language", i), title, selected.contains(m.id))
                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_language(i, cx))),
            );
        }
        list.when(self.step().tool == Word, |r| {
            r.child(form::hint(tr("word-limitations")))
        })
    }
    pub(super) fn force(&self, cx: &Context<Self>) -> Div {
        section().child(form::toggle_row(
            "ocr-force",
            self.step().options.ocr.force,
            cx,
            |v, cx| {
                v.options_mut().ocr.force ^= true;
                cx.notify()
            },
        ))
    }
    fn essential(&self, cx: &Context<Self>) -> Div {
        let step = self.step();
        let o = step.options;
        let mut group = form::stack();
        if step.tool.document() {
            let pages: usize = self
                .plan
                .originals()
                .iter()
                .filter(|i| step.inputs.contains(&i.key))
                .map(|i| i.kind.pages())
                .sum();
            group =
                group.child(
                    section()
                        .child(field_row("quick-pages").child(div().child(pages.to_string())))
                        .when(step.tool != Merge && !self.formats().is_empty(), |r| {
                            r.child(divider()).child(field_row("flow-size").child(
                                self.pickers.field("flow-size", o.page, &PAGES, cx, |v, p| {
                                    v.options_mut().page = p
                                }),
                            ))
                        }),
                );
            return group;
        }
        match step.tool {
            Resize => group
                .child(
                    section()
                        .child(field_row("quick-axis").child(self.pickers.field(
                            "quick-axis",
                            o.axis,
                            &AXES,
                            cx,
                            Self::set_axis,
                        )))
                        .child(divider())
                        .child(
                            field_row("quick-size").child(
                                row()
                                    .w(px(100.))
                                    .child(self.input("quick-size", Field::Pixels, cx))
                                    .child(small("px")),
                            ),
                        ),
                )
                .child(form::hint(tr("quick-ratio"))),
            Convert => group.child(
                self.codecs(
                    cx,
                    section()
                        .child(field_row("flow-format").child(self.pickers.field(
                            "flow-format",
                            o.format,
                            &FORMATS,
                            cx,
                            |v, f| {
                                v.options_mut().format = f;
                                v.more = false;
                            },
                        )))
                        .child(divider()),
                ),
            ),
            Compress => group.when(!step.inputs.is_empty(), |r| {
                r.child(self.codecs(cx, section()))
            }),
            Markdown => self.document_fields(cx),
            Extract | Word | Searchable => group.child(self.languages(cx)),
            Strip => group.child(self.checklist(cx)),
            Optimize => group.child(form::hint(tr("flow-lossless"))),
            _ => unreachable!(),
        }
    }

    fn extra(&self, cx: &Context<Self>) -> Option<Div> {
        let o = self.step().options;
        let matte = || {
            field_row("flow-matte").child(self.pickers.field(
                "flow-matte",
                o.black,
                &COLORS,
                cx,
                |v, b| v.options_mut().black = b,
            ))
        };
        Some(match self.step().tool {
            Markdown if self.document_extra_available() => self.document_extra(cx),
            Extract => self.force(cx),
            Resize => section()
                .child(form::toggle_row("flow-upscale", o.upscale, cx, |v, cx| {
                    v.options_mut().upscale ^= true;
                    cx.notify()
                }))
                .when(self.formats().contains(&Format::Jpeg), |r| {
                    r.child(divider()).child(self.quality_row(cx))
                }),
            Convert if self.matte() => section().child(matte()),
            Images | Combine if !self.formats().is_empty() => {
                section()
                    .when(o.page != Page::Auto, |r| {
                        r.child(field_row("flow-fit").child(self.pickers.field(
                            "flow-fit",
                            o.fit,
                            &FITS,
                            cx,
                            |v, f| v.options_mut().fit = f,
                        )))
                        .child(divider())
                    })
                    .child(
                        field_row("flow-margin").child(div().w(px(88.)).child(self.input(
                            "flow-margin",
                            Field::Margin,
                            cx,
                        ))),
                    )
                    .child(divider())
                    .child(matte())
            }
            _ => return None,
        })
    }

    pub(super) fn save_in(&self, cx: &Context<Self>) -> Div {
        save_in(
            self.folder.as_deref(),
            self.uses_results(),
            cx,
            |v, _, cx| {
                v.folder = None;
                cx.notify()
            },
            |v, w, cx| v.choose(w, cx),
        )
    }
    pub(super) fn quick(&self, w: &Window, cx: &Context<Self>) -> Div {
        let Mode::Quick(tool) = self.mode else {
            unreachable!()
        };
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
            form::subtitle_action(
                self.count_label(),
                if tool.combined() {
                    "quick-order"
                } else {
                    "quick-change"
                },
                cx,
                |v, cx| v.go(Screen::Pick, cx),
            )
            .into_any_element()
        };
        let submit = form::submit(
            "quick-apply",
            "quick-apply",
            if scanning {
                form::ButtonState::Loading
            } else {
                (self.valid() && self.model_problem(cx).is_none() && self.picker.is_none()).into()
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
                tool.label(),
                Some(submit),
                dark,
                cx,
            ));
        if scanning {
            return root.child(form::loading("flow-scan"));
        }

        let show = self
            .pickers
            .field("quick-show", self.show, &PLACES, cx, Self::set_show);
        let delivery = section()
            .child(if tool == Markdown {
                form::wide_picker("quick-show", show)
            } else {
                field_row("quick-show").child(show)
            })
            .when(self.quick_output() == QuickOutput::CopyOrUpdate, |r| {
                r.child(divider())
                    .child(form::toggle_row("quick-copy", self.copy, cx, |v, cx| {
                        v.copy = !v.copy;
                        cx.notify()
                    }))
            })
            .when(self.save_row(), |r| {
                r.child(divider()).child(self.save_in(cx))
            });
        let body = form::stack()
            .when(
                tool.uses_ocr() || matches!(tool, Markdown | Optimize),
                |b| {
                    let skipped = self.scan_errors().count();
                    b.when(skipped > 0, |b| {
                        b.child(form::hint(format!("{} {skipped}", tr("flow-skipped"))))
                    })
                },
            )
            .child(self.essential(cx))
            .child(delivery)
            .when_some(self.extra(cx), |b, extra| {
                b.child(row().child(action("quick-more", self.more, cx, |v, _, cx| {
                    v.more = !v.more;
                    v.field = None;
                    cx.notify()
                })))
                .when(self.more, |b| b.child(extra))
            })
            .when_some(self.model_problem(cx).or_else(|| self.issue()), |b, e| {
                b.child(form::validation(tr(e)))
            });
        root.child(form::scroll("quick-controls", &self.scroll).child(self.fit_body(body, cx)))
    }

    pub(super) fn set_axis(&mut self, axis: Axis) {
        self.options_mut().axis = axis;
    }
    pub(super) fn set_show(&mut self, show: Show) {
        self.show = show;
    }
}

#[derive(Default)]
pub(super) struct DocumentEdits {
    pub mode: bool,
    pub sheets: bool,
    pub language: bool,
}
pub(super) const MODES: [(markdown::Mode, &str); 3] = [
    (markdown::Mode::Auto, "flow-auto"),
    (markdown::Mode::Off, "md-off"),
    (markdown::Mode::Force, "md-force"),
];
pub(super) const SHEETS: [(bool, &str); 2] = [(false, "md-visible"), (true, "md-all")];

impl Panel {
    fn workbooks(&self) -> impl Iterator<Item = &Original> {
        self.plan
            .files
            .iter()
            .filter(|f| !f.sheets.is_empty() && self.step().inputs.contains(&f.key))
    }
    pub(super) fn document_fields(&self, cx: &Context<Self>) -> Div {
        let step = self.step();
        let d = step.options.markdown;
        let pdf = self.plan.has_pdf(step);
        let excel = self.workbooks().next().is_some();
        if !pdf && !excel {
            return div().child(form::hint(tr("md-output")));
        }
        let id = step.id;
        let mut fields = section();
        if pdf {
            fields = fields.child(field_row("md-mode").child(self.pickers.field(
                "md-mode",
                d.mode,
                &MODES,
                cx,
                |v, mode| {
                    let id = v.step().id;
                    v.document_edits.entry(id).or_default().mode = true;
                    v.step_mut().options.markdown.mode = mode
                },
            )));
        }
        if excel {
            let custom = step.inputs.iter().any(|k| step.sheets.contains_key(k));
            let weak = cx.weak_entity();
            let current = if custom { 2 } else { usize::from(d.all) };
            let choices: &'static [(usize, &str)] = if custom {
                &[(0, "md-visible"), (1, "md-all"), (2, "md-custom")]
            } else {
                &[(0, "md-visible"), (1, "md-all")]
            };
            fields = fields.when(pdf, |f| f.child(divider())).child(
                field_row("md-sheets").child(self.pickers.select(
                    "md-sheets",
                    current,
                    choices,
                    move |choice, cx| {
                        if choice < 2 {
                            let _ = weak.update(cx, |v, cx| {
                                v.document_edits.entry(id).or_default().sheets = true;
                                v.step_mut().options.markdown.all = choice == 1;
                                v.step_mut().sheets.clear();
                                cx.notify()
                            });
                        }
                    },
                )),
            );
        }
        fields
    }
    pub(super) fn document_extra_available(&self) -> bool {
        self.plan.needs_models(self.step()) || self.workbooks().next().is_some()
    }
    pub(super) fn document_extra(&self, cx: &Context<Self>) -> Div {
        let mut body = form::stack();
        if self.plan.needs_models(self.step()) {
            body = body.child(self.languages(cx))
        }
        let mut index = 0;
        for f in self.workbooks() {
            let key = f.key;
            let name = f
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let selected = self.step().sheets.get(&key);
            let checked = |sheet: &markdown::Sheet| {
                selected.map_or(self.step().options.markdown.all || sheet.visible, |v| {
                    v.contains(&sheet.name)
                })
            };
            let count = f.sheets.iter().filter(|s| checked(s)).count();
            let mut list = section().child(form::small(ltr(name))).child(
                form::Selection::new(count, f.sheets.len())
                    .with_hidden(selected.is_some_and(|v| !v.is_empty()))
                    .controls(("bulk-workbook", index), cx, move |v, all, _| {
                        v.select_sheets(key, all)
                    }),
            );
            for (j, sheet) in f.sheets.iter().enumerate() {
                let selected = checked(sheet);
                let title = if sheet.visible {
                    sheet.name.clone()
                } else {
                    format!("{} · {}", sheet.name, tr("md-hidden"))
                };
                list = list.child(
                    form::check_row(("md-sheet", index), title, selected).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.toggle_sheet(key, j);
                            cx.notify()
                        },
                    )),
                );
                index += 1usize;
            }
            body = body.child(list)
        }
        body
    }
    pub(super) fn select_sheets(&mut self, key: Input, all: bool) {
        let Some(f) = self.plan.files.iter().find(|f| f.key == key) else {
            return;
        };
        let names = f
            .sheets
            .iter()
            .filter(|_| all)
            .map(|s| s.name.clone())
            .collect();
        self.step_mut().sheets.insert(key, names);
    }
    pub(super) fn toggle_sheet(&mut self, key: Input, j: usize) {
        let Some(f) = self.plan.files.iter().find(|f| f.key == key) else {
            return;
        };
        let all = self.step().options.markdown.all;
        let names = f
            .sheets
            .iter()
            .filter(|s| all || s.visible)
            .map(|s| s.name.clone())
            .collect();
        let name = f.sheets[j].name.clone();
        let set = self.step_mut().sheets.entry(key).or_insert(names);
        if set.contains(&name) {
            set.retain(|n| *n != name)
        } else {
            set.push(name)
        }
    }
}
