use super::*;
use crate::i18n::counted;
use crate::ui::components::{
    finding::FindingRow,
    region::{Edit, Mode, RegionId},
    text_preview::{isolate, line_starts},
};

impl Panel {
    pub(super) fn leave(&mut self) {
        let after = self.after;
        let image = self.image.take();
        if let Some(place) = self.model.locations.get_mut(self.model.active) {
            place.after = after;
            if let Some(img) = image {
                place.position = img.position;
            }
        }
    }

    pub(super) fn visit(&mut self, i: usize, cx: &mut Context<Self>) {
        self.leave();
        self.load(i, cx);
    }

    fn visit_page(&mut self, i: usize, n: usize, cx: &mut Context<Self>) {
        self.leave();
        self.locations[i].page = n;
        self.load(i, cx);
    }

    pub(super) fn load(&mut self, i: usize, cx: &mut Context<Self>) {
        self.reset();
        self.active = i;
        let m = &mut self.model;
        let place = &mut m.locations[i];
        m.after = place.after;
        if let Some(doc) = m.batch.as_ref().unwrap().files[i].pages[place.page].as_ref() {
            if place.lines.is_empty() {
                place.lines = line_starts(&doc.text)
            }
            if let Some(frame) = &place.frame {
                let mut image = Regions::new(frame);
                image.position = place.position.clone();
                m.image = Some(image);
            } else if place.text.is_none() {
                place.text = Some(TextPreview::source(doc.text.clone(), cx));
            }
        }
        self.resolve_detail(cx);
        cx.notify();
    }

    // Only the active zoomed image needs the full oriented source. Dropping
    // this task on navigation also drops its pending assignment to the canvas.
    fn resolve_detail(&mut self, cx: &mut Context<Self>) {
        if self.detail.is_some() || !self.image.as_ref().is_some_and(Regions::needs_detail) {
            return;
        }
        let i = self.active;
        let n = self.locations[i].page;
        let count = self.locations[i].pages.len();
        let doc = self.document().unwrap();
        let stamp = doc.stamp.clone();
        let spec = doc.picture.as_ref().and_then(|pic| pic.page);
        let path = self.batch.as_ref().unwrap().files[i].source.path.clone();
        let work = cx.background_spawn(async move {
            let _guard = Progress::default().acquire(false)?;
            let bytes = stamp.checked(&path).map_err(|_| CHANGED)?;
            let pixels = if let Some(spec) = spec {
                spec.render(
                    &mut ocr::Document::for_redaction(&bytes, count)?,
                    n,
                    &Progress::default(),
                )?
            } else {
                pixels::decode(&bytes)?.pixels.into_rgba8()
            };
            Ok::<_, &'static str>(Regions::frame(pixels))
        });
        self.detail = Some(cx.spawn(async move |this, cx| {
            let frame = work.await;
            let _ = this.update(cx, |panel, cx| {
                if panel.active != i || panel.locations[i].page != n {
                    return;
                }
                panel.detail = None;
                if let Some(img) = &mut panel.image {
                    match frame {
                        Ok(frame) => img.set_detail(frame),
                        Err(error) => {
                            img.position.zoom = 0;
                            panel.note = Some(error);
                        }
                    }
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn mark(&mut self, refresh: bool, reveal: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else { return };
        let place = &self.locations[self.active];
        let hit = place.active.and_then(|id| doc.hits.get(id));
        if let Some(text) = &place.text {
            let next = refresh.then(|| {
                if self.after {
                    doc.after(&self.batch.as_ref().unwrap().preferences.marker)
                } else {
                    doc.text.clone()
                }
            });
            let mark = hit.filter(|_| !self.after).map(|h| h.range.clone());
            text.update(cx, |v, cx| v.update_source(next, mark, reveal, cx));
        }
        if reveal
            && let Some(pic) = &self.image
            && let Some(rect) = hit.and_then(|h| h.boxes.get(place.part))
        {
            pic.position.reveal(*rect);
        }
        cx.notify();
    }

    fn show_after(&mut self, after: bool, cx: &mut Context<Self>) {
        if self.after != after {
            self.after = after;
            self.mark(true, false, cx);
        }
    }

    fn locate(&mut self, id: usize, cx: &mut Context<Self>) {
        let refresh = self.after;
        self.after = false;
        self.compact_list = false;
        let m = &mut self.model;
        m.locations[m.active].active = Some(id);
        m.locations[m.active].part = 0;
        self.mark(refresh, true, cx);
    }

    fn change(&mut self, update: impl FnOnce(&mut Review) -> bool, cx: &mut Context<Self>) {
        let m = &mut self.model;
        let Some(doc) = m
            .batch
            .as_mut()
            .and_then(|b| b.files[m.active].pages[m.locations[m.active].page].as_mut())
        else {
            return;
        };
        if update(doc) {
            doc.reviewed = false;
            self.note = None;
            self.mark(self.after, false, cx);
        }
    }

    pub(super) fn search(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Review || self.applying {
            return;
        }
        let m = &mut self.model;
        let Some(doc) = m
            .batch
            .as_mut()
            .and_then(|b| b.files[m.active].pages[m.locations[m.active].page].as_mut())
        else {
            return;
        };
        let phrase = m.query.to_string();
        m.note = None;
        let id = doc.hits.len();
        match doc.search(&phrase) {
            Ok(0) if phrase.trim().is_empty() => (),
            Ok(0) if doc.text.contains(&phrase) => self.note = Some("red-duplicate"),
            Ok(0) => self.note = Some("red-not-found"),
            Ok(_) => {
                self.locations[self.active]
                    .scroll
                    .scroll_to_item(id, gpui::ScrollStrategy::Center);
                self.locate(id, cx)
            }
            Err(err) => self.note = Some(err),
        }
        cx.notify();
    }

    fn decision_row(&self, id: usize, dark: bool, cx: &Context<Self>) -> gpui::AnyElement {
        let doc = self.document().unwrap();
        let h = &doc.hits[id];
        let pos = &self.locations[self.active];
        let manual = h.category == MANUAL;
        let (value, location, context) = if manual {
            let [x, y, a, b] = h.boxes[0];
            (
                format!("{} × {} px", a - x, b - y),
                format!("x {x} · y {y}"),
                String::new(),
            )
        } else {
            let first = h.range.start;
            let last = h.range.end;
            let start = doc.text[..first]
                .char_indices()
                .rev()
                .take_while(|(_, c)| *c != '\n')
                .take(17)
                .last()
                .map_or(first, |(i, _)| i);
            let stop = last
                + doc.text[last..]
                    .chars()
                    .take_while(|c| *c != '\n')
                    .take(17)
                    .map(char::len_utf8)
                    .sum::<usize>();
            let line = pos.lines.partition_point(|&offset| offset <= first);
            let where_ = if let Some(r) = h.boxes.first() {
                format!("x {} · y {}", r[0], r[1])
            } else {
                let col = doc.text[pos.lines[line - 1]..first].chars().count() + 1;
                format!("{line}:{col}")
            };
            let value = doc.text[first..last]
                .chars()
                .take(96)
                .collect::<String>()
                .replace(['\n', '\r'], " ");
            let context = format!(
                "{}{}{}",
                &doc.text[start..first],
                value,
                &doc.text[last..stop]
            )
            .replace(['\n', '\r'], " ");
            (value, where_, context)
        };
        let row = FindingRow {
            index: id,
            value,
            location,
            context,
            checked: h.selected,
            current: pos.active == Some(id),
            category: tr(match h.category {
                MANUAL => "red-manual",
                CUSTOM => "red-custom",
                k => CATEGORIES[k],
            }),
        };
        let delete = (!self.after
            && (manual || (row.current && h.selected && !h.boxes.is_empty())))
        .then(|| {
            secondary(("red-delete", id), "red-delete")
                .on_click(cx.listener(move |v, _, _, cx| v.remove_box(id, cx)))
        });
        row.render(
            dark,
            cx.listener(move |v, _, _, cx| v.locate(id, cx)),
            cx.listener(move |v, _, _, cx| {
                v.change(
                    |d| {
                        d.hits[id].selected ^= true;
                        true
                    },
                    cx,
                )
            }),
            delete,
        )
        .into_any_element()
    }

    pub(super) fn search_visible(&self, w: &Window) -> bool {
        if w.viewport_size().width.as_f32() < 804. && !self.compact_list {
            return false;
        }
        let Some(batch) = &self.batch else {
            return false;
        };
        let file = &batch.files[self.active];
        file.output.is_none()
            && self.document().is_some_and(|doc| {
                doc.picture.is_none()
                    || batch.preferences.enabled.contains(&true)
                    || !batch.query.trim().is_empty()
            })
    }

    fn findings(&self, doc: Option<&Review>, dark: bool, cx: &Context<Self>) -> Div {
        let panel =
            form::stack()
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(row().justify_between().child(small(tr(
                    if self.batch.as_ref().unwrap().files[self.active].pdf {
                        "red-page-findings"
                    } else {
                        "red-findings"
                    },
                ))));
        let Some(doc) = doc else {
            return panel.child(
                form::loading("red-scanning").debug_selector(|| "red-findings-busy".into()),
            );
        };
        let entity = cx.weak_entity();
        let list = gpui::uniform_list("red-list", doc.hits.len(), move |range, _, cx| {
            entity
                .update(cx, |v, cx| {
                    range.map(|id| v.decision_row(id, dark, cx)).collect()
                })
                .unwrap_or_default()
        })
        .track_scroll(&self.locations[self.active].scroll)
        .size_full()
        .min_h_0()
        .flex_1();
        panel
            .when(!self.search_hidden, |s| {
                s.child(
                    row()
                        .flex_none()
                        .child(div().min_w_0().flex_1().child(self.input(
                            "red-phrase",
                            Field::Search,
                            cx,
                        )))
                        .child(action("red-find", false, cx, Self::search)),
                )
            })
            .when(doc.hits.is_empty(), |s| s.child(hint(tr("red-none"))))
            .when(!doc.hits.is_empty(), |s| {
                s.child(
                    form::Selection::new(doc.selected(), doc.hits.len()).controls(
                        "red-hits",
                        cx,
                        |v, on, cx| {
                            v.change(
                                |doc| {
                                    if doc.hits.iter().all(|h| h.selected == on) {
                                        return false;
                                    }
                                    for h in &mut doc.hits {
                                        h.selected = on
                                    }
                                    true
                                },
                                cx,
                            )
                        },
                    ),
                )
                .child(divider())
                .child(list)
            })
    }

    pub(super) fn remove_box(&mut self, id: usize, cx: &mut Context<Self>) {
        let i = self.active;
        let part = if self.locations[i].active == Some(id) {
            self.locations[i].part
        } else {
            0
        };
        if !self
            .document()
            .is_some_and(|doc| doc.hits.get(id).is_some_and(|h| h.boxes.len() > part))
        {
            return;
        }
        self.locations[i].active = None;
        self.change(
            |d| {
                d.hits[id].boxes.remove(part);
                if d.hits[id].boxes.is_empty() {
                    d.hits.remove(id);
                }
                true
            },
            cx,
        )
    }

    fn edit_box(&mut self, edit: Edit, w: &mut Window, cx: &mut Context<Self>) -> Option<RegionId> {
        let i = self.active;
        let n = self.locations[i].page;
        let doc = self.batch.as_mut()?.files[i].pages[n].as_mut()?;
        let (id, part) = match edit {
            Edit::Select(key) => key,
            Edit::Set(Some(key @ (id, part)), rect) => {
                let b = doc.hits.get_mut(id)?.boxes.get_mut(part)?;
                if *b != rect {
                    *b = rect;
                    doc.reviewed = false;
                }
                key
            }
            Edit::Set(None, rect) => {
                if let Err(e) = doc.manual(rect) {
                    self.note = Some(e);
                    cx.notify();
                    return None;
                }
                doc.reviewed = false;
                (doc.hits.len() - 1, 0)
            }
        };
        self.field = None;
        w.focus(&self.focus, cx);
        self.note = None;
        let pos = &mut self.locations[i];
        if pos.active != Some(id) {
            pos.scroll.scroll_to_item(id, gpui::ScrollStrategy::Center);
        }
        pos.active = Some(id);
        pos.part = part;
        cx.notify();
        Some((id, part))
    }

    fn region(
        &self,
        img: &Regions,
        doc: Option<&Review>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let i = self.active;
        let weak = cx.weak_entity();
        let regions = doc
            .into_iter()
            .flat_map(|d| &d.hits)
            .enumerate()
            .filter(|(_, h)| h.selected)
            .flat_map(|(id, h)| {
                h.boxes
                    .iter()
                    .enumerate()
                    .map(move |(part, &r)| (r, (id, part)))
            })
            .collect();
        let pos = &self.locations[i];
        let page = pos.page;
        let active = pos.active.map(|id| (id, pos.part));
        img.view(
            regions,
            match doc {
                None => Mode::Pending,
                Some(_) if self.after => Mode::After,
                Some(_) => Mode::Before,
            },
            active,
            &self.viewport,
            move |edit, w, cx| {
                weak.update(cx, |v, cx| {
                    if v.active != i
                        || v.applying
                        || v.page != Page::Review
                        || v.locations[i].page != page
                        || v.after
                    {
                        return None;
                    }
                    v.edit_box(edit, w, cx)
                })
                .ok()
                .flatten()
            },
        )
    }

    fn preview_body(&self, doc: Option<&Review>, cx: &Context<Self>) -> Div {
        let view = form::stack()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();
        let tool = |key: &'static str, active: bool| {
            let style = if active {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Normal
            };
            crate::ui::components::button::with_state(key, key, style, doc.is_some().into())
        };
        let mut tools = row().flex_none();
        for (key, after) in [("video-before", false), ("video-after", true)] {
            tools = tools.child(
                tool(key, self.after == after)
                    .on_click(cx.listener(move |v, _, _, cx| v.show_after(after, cx))),
            );
        }
        // Keep the Fit viewport identical while the frame waits for its editable document.
        let pending = self.locations[self.active]
            .frame
            .as_ref()
            .filter(|_| doc.is_none())
            .map(Regions::new);
        let image = self.image.as_ref().or(pending.as_ref());
        let picture = image.is_some()
            || (doc.is_none() && !redact::markdown_file(&self.sources[self.active].path));
        if picture {
            let zoom = image.map_or(0, |img| img.position.zoom);
            tools = tools.child(div().flex_1());
            for (z, key) in [(0, "red-fit"), (1, "@100%"), (2, "@200%"), (4, "@400%")] {
                tools = tools.child(tool(key, zoom == z).on_click(cx.listener(
                    move |v, _, _, cx| {
                        if let Some(img) = &mut v.image {
                            img.position.zoom = z
                        }
                        v.resolve_detail(cx);
                        v.mark(false, true, cx);
                    },
                )));
            }
        } else {
            tools = tools.child(div().flex_1()).child(small(tr("red-source")));
        }
        let area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .debug_selector(|| "red-preview-area".into());
        let area = if let Some(img) = image {
            area.child(self.region(img, doc, cx))
        } else if let Some(text) = &self.locations[self.active].text {
            area.child(text.clone())
        } else {
            area.flex()
                .flex_col()
                .when(picture, |area| area.child(self.viewport.measure()))
                .child(
                    form::loading("red-loading-preview")
                        .debug_selector(|| "red-preview-busy".into()),
                )
        };
        let help = if !picture {
            "red-assets"
        } else if image.is_some_and(Regions::needs_detail) {
            "red-detail"
        } else {
            "red-drag"
        };
        view.child(tools).child(area).child(
            div()
                .when(doc.is_none(), |s| s.opacity(0.))
                .child(hint(tr(help))),
        )
    }
    fn confirm(&mut self, cx: &mut Context<Self>) {
        let m = &mut self.model;
        let batch = m.batch.as_mut().unwrap();
        let i = m.active;
        let n = m.locations[i].page;
        if let Some(doc) = &mut batch.files[i].pages[n] {
            doc.reviewed = true
        }
        let files = &batch.files;
        let next = (0..files.len())
            .map(|offset| (i + offset) % files.len())
            .find_map(|j| {
                let f = &files[j];
                if f.output.is_some() {
                    return None;
                }
                let start = if j == i { n + 1 } else { 0 };
                (0..f.pages.len())
                    .map(|k| (k + start) % f.pages.len())
                    .find(|&k| {
                        f.pages[k]
                            .as_ref()
                            .map_or(m.task.is_some() && f.error.is_none(), |d| !d.reviewed)
                    })
                    .map(|k| (j, k))
            });
        if let Some((j, k)) = next {
            self.visit_page(j, k, cx)
        }
        cx.notify();
    }

    pub(super) fn review(&self, w: &Window, cx: &Context<Self>, base: Div) -> Div {
        let width = w.viewport_size().width.as_f32();
        let dark = form::dark(w);
        let compact = width < 804.;
        let batch = self.batch.as_ref().unwrap();
        let files = &batch.files;
        let i = self.active;
        let f = &files[i];
        let scanning = self.task.is_some();
        let current = self.document();
        let n = self.locations[i].page;
        let pending = files.iter().any(|e| e.error.is_none() && e.pending());
        let unfinished = files.iter().filter(|e| e.output.is_none());
        let unreviewed = unfinished
            .clone()
            .filter(|e| e.error.is_none() && !e.reviewed())
            .count();
        let ready = unfinished.clone().filter(|e| e.ready()).count();
        let selected = unfinished.clone().map(|e| e.selected()).sum();
        let failed = unfinished.clone().filter(|e| e.error.is_some()).count();
        let retry = unfinished
            .clone()
            .any(|e| e.error.is_some() && !e.pending());
        let state = if f.output.is_some() {
            "red-created"
        } else if f.error.is_some() {
            "red-failed"
        } else if let Some(d) = current {
            if f.pdf && f.reviewed() && f.selected() == 0 {
                "red-pdf-skip"
            } else if !f.pdf && d.reviewed && d.selected() == 0 {
                "red-skipped"
            } else if d.reviewed && !f.pdf {
                "red-checked"
            } else if d.hits.is_empty() {
                "red-empty"
            } else if d.selected() == 0 {
                "red-unselected"
            } else if d.reviewed {
                "red-marked"
            } else {
                "red-ready"
            }
        } else if scanning
            && self.progress.file.load(Relaxed) == i + 1
            && self.progress.page.load(Relaxed) == n + 1
        {
            "red-scanning"
        } else {
            "red-pending"
        };
        let mut nav = row()
            .flex_none()
            .when(self.has_pdf, |r| r.child(small(tr("red-file"))))
            .child(
                crate::ui::components::button::with_state(
                    "red-prev",
                    "red-prev",
                    ButtonStyle::Normal,
                    (i > 0).into(),
                )
                .on_click(cx.listener(move |v, _, _, cx| v.visit(i - 1, cx))),
            )
            .child(small(isolate(&format!("{} / {}", i + 1, files.len()))))
            .child(
                crate::ui::components::button::with_state(
                    "red-next",
                    "red-next",
                    ButtonStyle::Normal,
                    (i + 1 < files.len()).into(),
                )
                .on_click(cx.listener(move |v, _, _, cx| v.visit(i + 1, cx))),
            )
            .child(
                label(isolate(
                    &f.source
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                ))
                .truncate(),
            );
        if compact && current.is_some() {
            nav = nav.child(action(
                if self.compact_list {
                    "red-preview"
                } else {
                    "red-list-button"
                },
                false,
                cx,
                |v, _, cx| {
                    v.compact_list ^= true;
                    cx.notify()
                },
            ))
        }
        let mut info = row()
            .flex_none()
            .min_h(px(if self.has_pdf { 26. } else { form::LINE_HEIGHT }))
            .when(f.pdf && f.error.is_none() && f.output.is_none(), |r| {
                let count = f.pages.len();
                r.child(small(tr("red-page")))
                    .child(
                        crate::ui::components::button::with_state(
                            "red-page-prev",
                            "red-page-prev",
                            ButtonStyle::Normal,
                            (n > 0).into(),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| v.visit_page(i, n - 1, cx))),
                    )
                    .child(small(isolate(&format!("{} / {}", n + 1, count))))
                    .child(
                        crate::ui::components::button::with_state(
                            "red-page-next",
                            "red-page-next",
                            ButtonStyle::Normal,
                            (n + 1 < count).into(),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| v.visit_page(i, n + 1, cx))),
                    )
            })
            .child(small(tr(state)))
            .when(f.pdf && current.is_some_and(|d| d.reviewed), |r| {
                r.child(small(tr("red-page-checked")))
            })
            .when_some(f.error.or(self.note), |r, n| {
                r.child(label(tr(n)).truncate())
            })
            .when(pending && !scanning, |r| {
                r.child(action("red-rescan", false, cx, |v, w, cx| {
                    v.run(false, w, cx)
                }))
            })
            .when(!scanning && f.error.is_some() && current.is_none(), |r| {
                r.child(action("red-rescan-file", false, cx, move |v, w, cx| {
                    v.rescan = Some(i);
                    v.run(false, w, cx)
                }))
            });
        let mut main = form::line().gap(px(12.)).min_h_0().flex_1();
        let doc = current.filter(|_| f.output.is_none());
        let waiting = doc.is_none() && scanning && f.error.is_none() && f.output.is_none();
        let available = doc.is_some() || waiting;
        if !f.pdf && doc.is_some_and(|d| d.selected() == 0) && self.note.is_none() {
            info = info.child(label(tr("red-unchanged")).truncate())
        }
        if !compact || !self.compact_list {
            let pane = card()
                .debug_selector(|| "red-preview-pane".into())
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_hidden();
            main = main.child(if available {
                pane.child(self.preview_body(doc, cx))
            } else {
                pane.child(hint(tr(f.error.unwrap_or(state))))
            })
        }
        if !compact || self.compact_list {
            let pane = card()
                .debug_selector(|| "red-findings-pane".into())
                .h_full()
                .overflow_hidden()
                .when(compact, |r| r.flex_1())
                .when(!compact, |r| r.w(px(334.)));
            main = main.child(if available {
                pane.child(self.findings(doc, dark, cx))
            } else {
                pane.child(small(tr(
                    if self.batch.as_ref().unwrap().files[self.active].pdf {
                        "red-page-findings"
                    } else {
                        "red-findings"
                    },
                )))
                .child(hint(tr(state)))
            })
        }
        let summary = [
            counted("red-ready-count", ready),
            counted("red-selected-count", selected),
            counted("red-unreviewed", unreviewed),
        ]
        .into_iter()
        .chain((failed > 0).then(|| counted("red-failed-count", failed)))
        .collect::<Vec<_>>()
        .join("   ·   ");
        let check = doc.is_some_and(|r| !r.reviewed);
        let controls = row()
            .flex_none()
            .child(action(
                if scanning { "flow-cancel" } else { "flow-done" },
                false,
                cx,
                Self::back,
            ))
            .when(scanning, |r| {
                r.child(small(format!(
                    "{} / {}",
                    self.progress.done.load(Relaxed),
                    files.len()
                )))
            })
            .child(div().flex_1())
            .when(check || waiting, |r| {
                r.child(
                    crate::ui::components::button::with_state(
                        "red-confirm",
                        "red-confirm",
                        ButtonStyle::Normal,
                        check.into(),
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.confirm(cx))),
                )
            })
            .child(form::submit(
                "red-batch",
                if retry { "red-retry" } else { "red-batch" },
                !scanning && batch.can_apply(),
                cx,
                |v, w, cx| v.run(true, w, cx),
            ));
        base.child(nav)
            .child(info)
            .child(main)
            .child(divider())
            .child(small(summary).flex_none())
            .child(controls)
    }
}
