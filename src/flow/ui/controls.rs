use super::*;
use gpui::Stateful;
use std::collections::HashMap;

pub(in crate::flow) fn input_controls<T: 'static>(
    id: usize,
    inputs: &[Input],
    group: InputGroup,
    cx: &Context<T>,
    update: fn(&mut T, &InputGroup, bool),
) -> form::ControlGroup {
    let count = group.keys.iter().filter(|k| inputs.contains(k)).count();
    form::Selection::new(count, group.keys.len())
        .with_hidden(inputs.iter().any(|k| k.producer() == group.producer))
        .controls(("bulk-input", id), cx, move |v, all, _| {
            update(v, &group, all)
        })
}

fn choice(
    cx: &Context<Panel>,
    key: &'static str,
    selected: bool,
    change: impl Fn(&mut Options) + 'static,
) -> form::Button {
    action(key, selected, cx, move |v, _, cx| {
        v.field = None;
        change(v.options_mut());
        cx.notify();
    })
}
fn shift(cx: &Context<Panel>, key: &'static str, i: usize, n: usize, steps: bool) -> form::Button {
    let delta = match key {
        "flow-up" => -1,
        "flow-down" => 1,
        _ => 0,
    };
    let allowed =
        i.checked_add_signed(delta).is_some_and(|j| j < n) && !(steps && n == 1 && delta == 0);
    crate::ui::components::button::with_state(
        (
            if steps { "steps" } else { "items" },
            3 * i + (delta + 1) as usize,
        ),
        key,
        ButtonStyle::Normal,
        allowed.into(),
    )
    .size(form::ButtonSize::Compact)
    .on_click(cx.listener(move |v, _, _, cx| {
        let j = i.saturating_add_signed(delta);
        if steps {
            if i == j {
                let removed = v.plan.steps.remove(i);
                v.inherited.remove(&removed.id);
            } else {
                v.plan.steps.swap(i, j)
            }
            v.edit(j.min(v.plan.steps.len() - 1), cx)
        } else {
            let inputs = &mut v.step_mut().inputs;
            if i == j {
                inputs.remove(i);
            } else {
                inputs.swap(i, j)
            }
            cx.notify()
        }
    }))
}
fn movement(cx: &Context<Panel>, i: usize, n: usize, steps: bool) -> Div {
    row().children(["flow-up", "flow-down", "×"].map(|key| shift(cx, key, i, n, steps)))
}
pub(super) fn detail(kind: Kind) -> String {
    match kind {
        Kind::Image(_, w, h) => ltr(format!("{w} × {h}")),
        Kind::Text => "TXT · UTF-8".into(),
        Kind::Docx | Kind::Xlsx | Kind::Markdown => kind.ext().to_ascii_uppercase(),
        Kind::Pdf(n) | Kind::ReadPdf(n) => format!(
            "{n} {}",
            tr(if n == 1 { "flow-page" } else { "flow-pages" })
        ),
    }
}
pub(super) fn muted(s: String) -> Div {
    small(s).truncate().text_ellipsis_middle()
}
pub(super) fn error(key: &str) -> Div {
    form::validation(tr(key))
}
pub(super) fn heading(text: String) -> Div {
    label(text)
        .truncate()
        .font_weight(gpui::FontWeight::SEMIBOLD)
}
impl Model {
    pub(super) fn formats(&self) -> Vec<Format> {
        let s = self.step();
        if s.tool == Convert {
            return vec![s.options.format];
        }
        self.plan
            .choices(self.active)
            .into_iter()
            .filter(|i| s.inputs.contains(&i.key))
            .filter_map(|i| match i.kind {
                Kind::Image(f, ..) => Some(f),
                _ => None,
            })
            .collect()
    }
    pub(super) fn visible_fields(&self) -> Vec<Field> {
        let mut fields = if self.is_quick() {
            vec![]
        } else {
            vec![Field::Name]
        };
        let t = self.step().tool;
        if t == Resize {
            fields.push(Field::Pixels)
        }
        if self.more && matches!(t, Images | Combine) {
            fields.push(Field::Margin)
        }
        fields
    }
    fn origin(&self, key: Input) -> String {
        if let Some(id) = key.producer() {
            self.plan
                .steps
                .iter()
                .position(|s| s.id == id)
                .map(|i| format!("{} {}", tr("flow-step"), i + 1))
                .unwrap_or_else(|| tr(MISSING))
        } else {
            tr("flow-source")
        }
    }
    pub(super) fn summary(&self, s: &Step) -> String {
        let o = s.options;
        match s.tool {
            Resize => format!("{} px", o.limit),
            Convert => o.format.ext().to_uppercase(),
            Images | Combine => format!(
                "{} · {} · {} pt",
                tr(match o.page {
                    Page::Auto => "flow-auto",
                    Page::A4 => "flow-a4",
                    Page::Letter => "flow-letter",
                }),
                tr(if o.fit == Fit::Contain {
                    "flow-contain"
                } else {
                    "flow-cover"
                }),
                o.margin
            ),
            Compress => format!(
                "JPEG {}% · PNG {}",
                o.quality,
                tr(if o.best { "flow-best" } else { "flow-fast" })
            ),
            Word => "DOCX".into(),
            Merge | Optimize | Searchable => tr("flow-pdf"),
            Extract => tr("flow-extract"),
            Markdown if !s.sheets.is_empty() => tr("md-custom"),
            Markdown => format!(
                "{} · {}",
                tr(quick::MODES[o.markdown.mode as usize].1),
                tr(quick::SHEETS[usize::from(o.markdown.all)].1)
            ),
            Strip => tr("flow-strip"),
        }
    }
    pub(super) fn steps(&self, cx: &Context<Panel>) -> Div {
        let preview = self.plan.preview();
        let mut list = card().p(px(6.)).gap(px(2.));
        for (i, s) in self.plan.steps.iter().enumerate() {
            let summary = format!(
                "{} {}   ·   {}",
                tr("flow-inputs"),
                s.inputs.len(),
                self.summary(s)
            );
            list = list.child(
                row()
                    .p(px(5.))
                    .rounded(px(8.))
                    .when(i == self.active, |r| r.bg(rgba(0x087aff1e)))
                    .child(
                        div()
                            .id(("select-step", i))
                            .min_w_0()
                            .flex_1()
                            .cursor_pointer()
                            .child(div().truncate().child(format!(
                                "{}.  {}   ·   {}",
                                i + 1,
                                tr(s.tool.label()),
                                s.name
                            )))
                            .child(match preview[i] {
                                Ok(_) => muted(summary),
                                Err(e) => error(e),
                            })
                            .on_click(cx.listener(move |v, _, _, cx| v.edit(i, cx))),
                    )
                    .child(movement(cx, i, self.plan.steps.len(), true)),
            );
        }
        list
    }
    pub(super) fn scan_errors(&self) -> impl Iterator<Item = (&Path, &'static str)> {
        self.plan.files.iter().filter_map(|file| {
            let reason = match &file.info {
                Err(reason) => *reason,
                Ok((_, Kind::ReadPdf(_))) if matches!(self.step().tool, Searchable | Optimize) => {
                    "flow-form"
                }
                _ => return None,
            };
            (!matches!(reason, UNSUPPORTED | "flow-folder"))
                .then_some((file.path.as_path(), reason))
        })
    }

    pub(super) fn scan_warning(path: &Path, reason: &str) -> Div {
        row()
            .child(
                label(ltr(path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()))
                .truncate(),
            )
            .child(error(reason))
    }

    pub(super) fn order(&self, cx: &Context<Panel>) -> Div {
        let s = self.step();
        let choices: HashMap<_, _> = self
            .plan
            .choices(self.active)
            .into_iter()
            .map(|i| (i.key, i))
            .collect();
        let mut list = card().child(
            row()
                .child(heading(tr(if s.tool.combined() {
                    "flow-order"
                } else {
                    "flow-inputs"
                })))
                .when(!self.is_quick(), |r| {
                    r.child(action("flow-select", false, cx, |v, _, cx| {
                        v.go(Screen::Pick, cx)
                    }))
                }),
        );
        let excluded = self.plan.files.len()
            - s.inputs
                .iter()
                .filter(|k| matches!(k, Input::Shelf(_)))
                .count();
        list = list.child(small(format!(
            "{} {}  ·  {} {}",
            tr("flow-inputs"),
            s.inputs.len(),
            tr("flow-skipped"),
            excluded
        )));
        if self.active == 0 {
            for (file, reason) in self.scan_errors() {
                list = list.child(Self::scan_warning(file, reason));
            }
        }
        for (i, key) in s.inputs.iter().enumerate() {
            let entry = if let Some(item) = choices.get(key).filter(|x| s.tool.accepts(x.kind)) {
                label(format!("{}.  {}", i + 1, ltr(item.name.clone())))
                    .truncate()
                    .child(muted(format!(
                        "{}   ·   {}",
                        self.origin(*key),
                        detail(item.kind)
                    )))
            } else {
                div().flex_1().child(error(MISSING))
            };
            list = list.child(
                row()
                    .child(entry)
                    .child(movement(cx, i, s.inputs.len(), false)),
            )
        }
        list
    }
    fn option_row(
        &self,
        i: usize,
        key: Input,
        text: String,
        subtitle: String,
        allowed: bool,
        cx: &Context<Panel>,
    ) -> Stateful<Div> {
        let checked = self.step().inputs.contains(&key);
        row()
            .id(("choose-input", i))
            .debug_selector(move || format!("choose-input-{i}"))
            .rounded(px(7.))
            .p(px(6.))
            .when(checked, |r| r.bg(rgba(0x087aff15)))
            .when(allowed, |r| {
                r.cursor_pointer()
                    .hover(|r| r.bg(rgba(0x88888825)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.step_mut().toggle_input(key);
                        cx.notify()
                    }))
            })
            .child(
                div()
                    .w(px(20.))
                    .text_color(rgb(0x1683fb))
                    .child(if checked {
                        "✓"
                    } else if allowed {
                        "+"
                    } else {
                        "–"
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(div().truncate().child(ltr(text)))
                    .child(muted(subtitle)),
            )
    }
    pub(super) fn input_list(&self, cx: &Context<Panel>) -> Div {
        let s = self.step();
        let mut prev = card().child(row().child(heading(tr("flow-prior"))));
        let choices = self.plan.choices(self.active);
        let controls = |index, source| {
            let compatible = choices
                .iter()
                .filter(|i| s.tool.accepts(i.kind))
                .map(|i| i.key);
            input_controls(
                index,
                &s.inputs,
                InputGroup::new(source, compatible),
                cx,
                |v, group, all| v.step_mut().select_inputs(group, all),
            )
        };
        let mut originals = card()
            .child(row().child(heading(tr("flow-originals"))))
            .child(controls(0, None));
        let mut index = 0;
        for (stage, step) in self.plan.steps[..self.active].iter().enumerate() {
            let src = Some(step.id);
            prev = prev
                .child(small(format!(
                    "{} {} · {}",
                    tr("flow-step"),
                    stage + 1,
                    tr(step.tool.label())
                )))
                .child(controls(stage + 1, src));
            for i in choices.iter().filter(|i| i.key.producer() == src) {
                let ok = s.tool.accepts(i.kind);
                let d = if ok {
                    detail(i.kind)
                } else {
                    tr("flow-incompatible")
                };
                prev = prev.child(self.option_row(
                    index,
                    i.key,
                    i.name.clone(),
                    format!("{}   ·   {}", self.origin(i.key), d),
                    ok,
                    cx,
                ));
                index += 1;
            }
        }
        if index == 0 {
            prev = prev.child(small(tr("flow-none")))
        }
        for file in &self.plan.files {
            let name = file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let valid = file
                .info
                .as_ref()
                .map(|(_, k)| *k)
                .map_err(|e| *e)
                .and_then(|k| {
                    if s.tool.accepts(k) {
                        Ok(k)
                    } else {
                        Err("flow-incompatible")
                    }
                });
            let subtitle = format!(
                "{}   ·   {}",
                valid.map(detail).unwrap_or_else(tr),
                ltr(file
                    .path
                    .parent()
                    .unwrap_or(Path::new(""))
                    .display()
                    .to_string())
            );
            originals = originals.child(self.option_row(
                index,
                file.key,
                name,
                subtitle,
                valid.is_ok(),
                cx,
            ));
            index += 1;
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(!self.is_quick(), |v| v.child(prev))
            .child(originals)
            .when(self.is_quick() && s.tool.combined(), |v| {
                v.child(self.order(cx))
            })
    }
}
impl Panel {
    pub(super) fn quality_row(&self, cx: &Context<Self>) -> Div {
        form::field_row("flow-quality").child(crate::ui::components::slider::percent_slider(
            "flow-quality",
            self.step().options.quality,
            cx.listener(|v, value: &u8, _, cx| {
                v.field = None;
                v.note = None;
                v.options_mut().quality = *value;
                cx.notify();
            }),
        ))
    }
    pub(super) fn field_row(&self, key: &'static str, f: Field, cx: &Context<Self>) -> Div {
        row().child(label(tr(key))).child(self.input(key, f, cx))
    }
    pub(super) fn controls(&self, cx: &Context<Self>) -> Div {
        let s = self.step();
        let o = s.options;
        let mut body = card().child(self.field_row("flow-name", Field::Name, cx));
        match s.tool {
            Resize => {
                body = body
                    .child(
                        row()
                            .child(label(tr("flow-axis")))
                            .child(choice(cx, "flow-long", o.axis == Axis::Long, |o| {
                                o.axis = Axis::Long
                            }))
                            .child(choice(cx, "flow-width", o.axis == Axis::Width, |o| {
                                o.axis = Axis::Width
                            }))
                            .child(choice(cx, "flow-height", o.axis == Axis::Height, |o| {
                                o.axis = Axis::Height
                            })),
                    )
                    .child(self.field_row("flow-pixels", Field::Pixels, cx))
                    .child(
                        row()
                            .child(label(tr("flow-presets")))
                            .children([640, 1280, 1920].map(|p| {
                                let key = match p {
                                    640 => "flow-s",
                                    1280 => "flow-m",
                                    _ => "flow-l",
                                };
                                action(key, o.limit == p, cx, move |v, _, cx| {
                                    v.field = None;
                                    v.options_mut().limit = p;
                                    v.fields[1] = p.to_string().into();
                                    cx.notify()
                                })
                            })),
                    );
            }
            Convert => {
                body = body.child(
                    row()
                        .child(label(tr("flow-format")))
                        .child(choice(cx, "flow-jpeg", o.format == Format::Jpeg, |o| {
                            o.format = Format::Jpeg
                        }))
                        .child(choice(cx, "flow-png", o.format == Format::Png, |o| {
                            o.format = Format::Png
                        }))
                        .child(choice(cx, "flow-webp", o.format == Format::Webp, |o| {
                            o.format = Format::Webp
                        })),
                )
            }
            Strip => body = body.child(self.checklist(cx)),
            Images | Combine => {
                body = body.child(
                    row()
                        .child(label(tr("flow-size")))
                        .child(choice(cx, "flow-auto", o.page == Page::Auto, |o| {
                            o.page = Page::Auto
                        }))
                        .child(choice(cx, "flow-a4", o.page == Page::A4, |o| {
                            o.page = Page::A4
                        }))
                        .child(choice(cx, "flow-letter", o.page == Page::Letter, |o| {
                            o.page = Page::Letter
                        })),
                )
            }
            Markdown => body = body.child(self.document_fields(cx)),
            Extract | Word | Searchable => body = body.child(self.languages(cx)),
            Optimize => body = body.child(form::hint(tr("flow-lossless"))),
            Merge => body = body.child(form::hint(tr("flow-merge-note"))),
            Compress => (),
        }
        if (s.tool == Markdown && self.document_extra_available())
            || matches!(s.tool, Resize | Images | Combine | Extract)
            || (s.tool == Convert && o.format == Format::Jpeg)
        {
            body = body.child(row().child(action(
                if self.more { "flow-less" } else { "flow-more" },
                false,
                cx,
                |v, _, cx| {
                    v.more = !v.more;
                    v.field = None;
                    cx.notify()
                },
            )));
        }
        if self.more && s.tool == Markdown && self.document_extra_available() {
            body = body.child(self.document_extra(cx))
        }
        if self.more && s.tool == Extract {
            body = body.child(self.force(cx));
        }
        if self.more && s.tool == Resize {
            body = body.child(toggle("flow-upscale", o.upscale, cx, |v, cx| {
                v.options_mut().upscale ^= true;
                cx.notify()
            }))
        }
        if self.more && matches!(s.tool, Images | Combine) {
            if o.page != Page::Auto {
                body = body.child(
                    row()
                        .child(label(tr("flow-fit")))
                        .child(choice(cx, "flow-contain", o.fit == Fit::Contain, |o| {
                            o.fit = Fit::Contain
                        }))
                        .child(choice(cx, "flow-cover", o.fit == Fit::Cover, |o| {
                            o.fit = Fit::Cover
                        })),
                );
            }
            body = body.child(self.field_row("flow-margin", Field::Margin, cx));
        }
        let formats = self.formats();
        if self.more
            && (matches!(s.tool, Images | Combine)
                || (s.tool == Convert && o.format == Format::Jpeg))
        {
            body = body.child(
                row()
                    .child(label(tr("flow-matte")))
                    .child(choice(cx, "flow-white", !o.black, |o| o.black = false))
                    .child(choice(cx, "flow-black", o.black, |o| o.black = true)),
            )
        }
        if matches!(s.tool, Convert | Compress) || (self.more && s.tool == Resize) {
            if formats.contains(&Format::Jpeg) {
                body = body.child(self.quality_row(cx))
            }
            if formats.contains(&Format::Png) {
                body = body.child(
                    row()
                        .child(label("PNG"))
                        .child(choice(cx, "flow-fast", !o.best, |o| o.best = false))
                        .child(choice(cx, "flow-best", o.best, |o| o.best = true)),
                )
            }
            if formats.contains(&Format::Webp) {
                body = body.child(form::hint(tr("flow-webp-note")))
            }
        }
        body
    }
}
