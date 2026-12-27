use super::labels::{ReviewSummary, context};
use super::*;
use crate::ui::components::{
    button,
    finding::FindingRow,
    navigation,
    region::{Edit, Mode, RegionId},
    text_preview::{Highlights, isolate, line_starts},
};
pub(super) fn compact(w: &Window) -> bool {
    w.viewport_size().width.as_f32() < 804.
}

impl Panel {
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        let after = self.after;
        let image = self.image.take();
        if let Some(place) = self.model.locations.get_mut(self.model.active) {
            place.after = after;
            if let Some(text) = &place.text {
                text.update(cx, |v, _| v.invalidate_actions());
            }
            if let Some(img) = image {
                place.position = img.position;
            }
        }
    }

    pub(super) fn visit(&mut self, i: usize, cx: &mut Context<Self>) {
        self.leave(cx);
        self.load(i, cx);
    }

    fn visit_page(&mut self, i: usize, n: usize, cx: &mut Context<Self>) {
        self.leave(cx);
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
                let text = TextPreview::source(doc.text.clone(), cx);
                if let Some(book) = &doc.book {
                    text.update(cx, |v, _| {
                        v.annotate(book.labels(doc, false), "red-sheet-section")
                    });
                }
                if let Some(word) = &doc.word {
                    text.update(cx, |v, _| {
                        v.annotate(word.labels(&doc.text), "red-word-section")
                    });
                }
                selection::bind(&text, i, place.page, doc, cx);
                place.text = Some(text);
            }
        }
        if self.matches.show_scan_counts
            && let Some(doc) = self.document()
        {
            self.matches.feedback = doc.initial.map(Ok);
        }
        self.resolve_detail(cx);
        self.mark(false, false, cx);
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
            let matches = (!self.after).then(|| {
                let ranges = |checked| {
                    redact::merged(
                        doc.hits
                            .iter()
                            .filter(|h| h.selected == checked)
                            .map(|h| h.range.clone()),
                    )
                };
                Highlights {
                    checked: ranges(true),
                    unchecked: ranges(false),
                }
            });
            text.update(cx, |v, cx| {
                if refresh && let Some(book) = &doc.book {
                    v.annotate(book.labels(doc, self.after), "red-sheet-section");
                }
                v.update_source(next, mark, reveal, matches, cx)
            });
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
            self.help_open = false;
            self.mark(true, false, cx);
        }
    }

    pub(super) fn locate(&mut self, id: usize, cx: &mut Context<Self>) {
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
            doc.invalidate_review();
            self.note = None;
            self.mark(self.after, false, cx);
        }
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
            let line = pos.lines.partition_point(|&offset| offset <= first);
            let part = if pos.active == Some(id) { pos.part } else { 0 };
            let where_ = if let Some(book) = &doc.book {
                book.location(first)
            } else if let Some(word) = &doc.word {
                word.location(first)
            } else if let Some(r) = h.boxes.get(part) {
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
            (
                value,
                where_,
                context(
                    &doc.text,
                    &h.range,
                    doc.picture.as_ref().map_or(&[], |pic| pic.words()),
                ),
            )
        };
        let row = FindingRow {
            index: id,
            value,
            location,
            context: if doc.partial_word(h) {
                tr("red-whole-word")
            } else {
                context
            },
            checked: h.selected,
            current: pos.active == Some(id),
            category: tr(match h.category {
                MANUAL => "red-manual",
                CUSTOM => "red-custom",
                redact::pattern::REGEX => "red-regex",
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
        if compact(w) && !self.compact_list {
            return false;
        }
        let Some(batch) = &self.batch else {
            return false;
        };
        let file = &batch.files[self.active];
        file.output.is_none()
            && self.document().is_some_and(|d| {
                !d.text.is_empty() && d.picture.as_ref().is_none_or(|pic| !pic.words().is_empty())
            })
    }

    fn is_book(&self) -> bool {
        redact::workbook_file(&self.sources[self.active].path)
    }
    fn is_word(&self) -> bool {
        redact::word_file(&self.sources[self.active].path)
    }
    fn findings_title(&self) -> &'static str {
        if self.is_book() {
            "red-sheet-findings"
        } else if self.is_word() {
            "red-word-findings"
        } else if self.batch.as_ref().unwrap().files[self.active].pdf {
            "red-page-findings"
        } else if self.document().is_some_and(|d| d.picture.is_some()) {
            "red-image-findings"
        } else {
            "red-findings"
        }
    }
    fn findings(&self, doc: Option<&Review>, dark: bool, cx: &Context<Self>) -> Div {
        let panel = form::stack().size_full().min_w_0().min_h_0().child(
            row()
                .flex_none()
                .child(form::heading(tr(self.findings_title()))),
        );
        let Some(doc) = doc else {
            return panel.child(
                form::loading("red-scanning").debug_selector(|| "red-findings-busy".into()),
            );
        };
        let panel = if self.search_hidden {
            panel.child(hint(tr("red-regex-no-text")))
        } else {
            panel.child(self.match_controls(doc, dark, cx))
        };
        if self.matches.help {
            return panel.child(
                form::scroll("red-regex-guide", &self.matches.help_scroll)
                    .child(self.pattern_help(doc.word.is_some(), doc.book.is_some())),
            );
        }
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
                    doc.invalidate_review();
                }
                key
            }
            Edit::Set(None, rect) => {
                if let Err(e) = doc.manual(rect) {
                    self.note = Some(e);
                    cx.notify();
                    return None;
                }
                doc.invalidate_review();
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

    fn preview_body(&self, doc: Option<&Review>, dark: bool, cx: &Context<Self>) -> Div {
        let view = form::stack()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();
        // Keep the Fit viewport identical while the frame waits for its editable document.
        let pending = self.locations[self.active]
            .frame
            .as_ref()
            .filter(|_| doc.is_none())
            .map(Regions::new);
        let image = self.image.as_ref().or(pending.as_ref());
        let picture = image.is_some()
            || (doc.is_none()
                && !self.is_book()
                && !self.is_word()
                && !redact::text_file(&self.sources[self.active].path));
        let mut tools = row()
            .justify_between()
            .flex_none()
            .child(navigation::segments(
                [("red-original", false), ("red-after", true)],
                self.after,
                doc.is_some(),
                dark,
                cx,
                Self::show_after,
            ));
        if picture {
            tools = tools.child(navigation::segments(
                [("red-fit", 0), ("@100%", 1), ("@200%", 2), ("@400%", 4)],
                image.map_or(0, |img| img.position.zoom),
                doc.is_some(),
                dark,
                cx,
                |v, z, cx| {
                    if let Some(img) = &mut v.image {
                        img.position.zoom = z
                    }
                    v.resolve_detail(cx);
                    v.mark(false, true, cx);
                },
            ));
        } else {
            tools = tools.child(
                small(tr(if self.is_book() {
                    "red-sheet-title"
                } else if self.is_word() {
                    "red-word-title"
                } else if redact::plain_file(&self.sources[self.active].path) {
                    "red-text-title"
                } else {
                    "red-source"
                }))
                .truncate(),
            );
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
        let help = row()
            .flex_none()
            .h(px(22.))
            .when(doc.is_none(), |s| s.opacity(0.));
        let help = help.when(
            !picture && doc.is_some() && !self.after && self.task.is_none(),
            |h| h.child(action("red-word-mark", false, cx, Self::use_selection)),
        );
        let help = if self.is_book() || self.is_word() {
            help.child(form::help(
                if self.is_book() {
                    "red-sheet-summary"
                } else {
                    "red-word-summary"
                },
                if self.is_book() {
                    "red-sheet-policy"
                } else {
                    "red-word-details"
                },
                self.help_open,
                dark,
                cx.listener(|v, _, _, cx| {
                    v.help_open = !v.help_open;
                    cx.notify()
                }),
            ))
        } else if !picture || self.after || image.is_some_and(Regions::needs_detail) {
            let key = if !picture && redact::plain_file(&self.sources[self.active].path) {
                "red-text-policy"
            } else if !picture {
                "red-assets"
            } else if image.is_some_and(Regions::needs_detail) {
                "red-detail"
            } else {
                "red-inspect"
            };
            help.child(small(tr(key)).truncate())
        } else {
            help.child(form::help(
                "red-draw",
                "red-drag",
                self.help_open,
                dark,
                cx.listener(|v, _, _, cx| {
                    v.help_open = !v.help_open;
                    cx.notify()
                }),
            ))
        };
        view.child(tools).child(area).child(help)
    }
    pub(super) fn confirm(&mut self, cx: &mut Context<Self>) {
        self.decide(false, cx)
    }

    pub(super) fn inspect_first(&self) -> bool {
        self.document().is_some_and(Review::needs_inspection)
            && (!self.after
                || self.compact_list
                || self
                    .image
                    .as_ref()
                    .is_some_and(|img| img.position.zoom != 0))
    }

    fn inspect_page(&mut self, cx: &mut Context<Self>) {
        self.compact_list = false;
        if let Some(image) = &mut self.image {
            image.position.zoom = 0;
        }
        self.show_after(true, cx);
        cx.notify();
    }

    fn decide(&mut self, unchanged: bool, cx: &mut Context<Self>) {
        if self.page != Page::Review || self.applying || self.mutation_pending() {
            return;
        }
        if self.inspect_first() {
            self.inspect_page(cx);
            return;
        }
        let visible = self.after
            && self.image.as_ref().is_some_and(|img| {
                self.document()
                    .is_some_and(|d| img.shows_masks(d.selected_boxes()))
            });
        let m = &mut self.model;
        let batch = m.batch.as_mut().unwrap();
        let i = m.active;
        let n = m.locations[i].page;
        if !batch.files[i].pages[n].as_mut().is_some_and(|d| {
            !d.reviewed
                && if unchanged {
                    visible && d.needs_inspection() && d.leave_unchanged()
                } else {
                    d.confirm(visible)
                }
        }) {
            return;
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
        let compact = compact(w);
        let batch = self.batch.as_ref().unwrap();
        let files = &batch.files;
        let i = self.active;
        let f = &files[i];
        let scanning = self.task.is_some();
        let current = self.document();
        let n = self.locations[i].page;
        let summary = ReviewSummary::new(batch, scanning);
        let conflict = current.is_some_and(Review::conflict);
        let state = if f.output.is_some() {
            "red-created"
        } else if f.error.is_some() {
            "red-failed"
        } else if let Some(d) = current {
            if conflict {
                "red-mask-conflict"
            } else if d.needs_inspection() && !d.reviewed && self.after && d.selected() == 0 {
                if f.pdf {
                    "red-unmasked-page"
                } else {
                    "red-no-image"
                }
            } else if !d.reviewed && d.overlaps_rejected(true) {
                "red-mask-replaced"
            } else if d.needs_inspection() && !d.reviewed {
                "red-verify-regions"
            } else if f.pdf && f.reviewed() && f.selected() == 0 {
                "red-pdf-skip"
            } else if f.pdf && d.reviewed && d.selected() == 0 {
                "red-page-unchanged"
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
            .h(px(26.))
            .child(
                form::heading(isolate(
                    &f.source
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                ))
                .debug_selector(|| "red-filename".into()),
            )
            .child(navigation::pager(
                ["red-file", "red-prev", "red-next"],
                i,
                files.len(),
                dark,
                cx,
                Self::visit,
            ));
        if compact {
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
                    v.help_open = false;
                    cx.notify()
                },
            ))
        }
        let mut info = row()
            .flex_none()
            .h(px(26.))
            .when(f.pdf && f.error.is_none() && f.output.is_none(), |r| {
                r.child(navigation::pager(
                    ["red-page", "red-page-prev", "red-page-next"],
                    n,
                    f.pages.len(),
                    dark,
                    cx,
                    move |v, k, cx| v.visit_page(i, k, cx),
                ))
            })
            .when(f.pdf && current.is_some_and(|d| d.reviewed), |r| {
                r.child(small(tr("red-page-checked")).flex_none())
            })
            .when(f.error.or(self.note).is_none(), |r| {
                r.child(small(tr(state)).min_w_0().truncate())
            })
            .when_some(f.error.or(self.note), |r, key| {
                r.child(label(tr(key)).truncate())
            })
            .when(summary.pending && !scanning, |r| {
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
        let unchanged = !f.pdf && doc.is_some_and(|d| d.selected() == 0);
        if unchanged && self.note.is_none() {
            info = info.child(label(tr("red-unchanged")).truncate())
        }
        if doc.is_some() && f.error.is_none() && (f.pdf || self.is_book()) {
            let key = if f.pdf {
                "red-pdf-summary"
            } else {
                "red-sheet-format"
            };
            info = info
                .when(!unchanged && self.note.is_none(), |r| {
                    r.child(div().flex_1())
                })
                .child(
                    small(tr(key))
                        .debug_selector(move || key.into())
                        .flex_none(),
                );
        }
        if !compact || !self.compact_list {
            let pane = card()
                .debug_selector(|| "red-preview-pane".into())
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_hidden();
            main = main.child(if available {
                pane.child(self.preview_body(doc, dark, cx))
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
                pane.child(small(tr(self.findings_title())))
                    .child(hint(tr(state)))
            })
        }
        let checking = self.mutation_pending();
        let inspect = self.inspect_first();
        let leave = !inspect && doc.is_some_and(|r| r.needs_inspection() && r.selected() == 0);
        let check = !checking
            && !conflict
            && !self.applying
            && doc.is_some_and(|r| {
                !r.reviewed
                    && (inspect
                        || !r.needs_inspection()
                        || self.image.as_ref().is_some_and(|img| !img.needs_detail()))
            });
        let blocked = self
            .matches
            .pending()
            .then_some("red-regex-running")
            .or_else(|| checking.then_some("flow-scan"))
            .or(summary.blocked);
        let reason = blocked.unwrap_or("red-keep-originals");
        let totals = row()
            .flex_none()
            .child(form::summary(summary.label()))
            .when(width >= 950., |r| r.child(small(tr(reason)).truncate()));
        let decision = button::with_state(
            if leave {
                "red-leave"
            } else if inspect {
                "red-inspect"
            } else {
                "red-confirm"
            },
            if inspect {
                "red-inspect-first"
            } else if leave {
                if f.pdf {
                    "red-leave-page"
                } else {
                    "red-skip-image"
                }
            } else if f.pdf {
                "red-confirm-page"
            } else {
                "red-confirm"
            },
            ButtonStyle::Normal,
            check.into(),
        )
        .on_click(cx.listener(move |v, event: &gpui::ClickEvent, _, cx| {
            if !check
                || event.click_count() > 1
                || v.active != i
                || v.locations.get(i).is_none_or(|p| p.page != n)
            {
                return;
            }
            if inspect {
                v.inspect_page(cx);
            } else if leave {
                v.decide(true, cx);
            } else {
                v.confirm(cx);
            }
        }));
        let controls = row()
            .flex_none()
            .child(action(
                if scanning { "flow-cancel" } else { "red-close" },
                false,
                cx,
                Self::back,
            ))
            .when(scanning && !compact, |r| {
                r.child(
                    small(format!(
                        "{} {} / {}",
                        tr("red-files-scanned"),
                        self.progress.done.load(Relaxed),
                        files.len()
                    ))
                    .min_w_0()
                    .truncate(),
                )
            })
            .when(!leave, |row| row.child(div().flex_1()))
            .child(decision)
            .when(leave, |row| row.child(div().flex_1()))
            .child(button::counted_submit(
                "red-batch",
                if summary.retry {
                    "red-retry"
                } else {
                    "red-batch"
                },
                summary.ready,
                blocked,
                cx,
                |v, w, cx| v.run(true, w, cx),
            ));
        base.child(nav)
            .child(info)
            .child(main)
            .child(divider())
            .child(
                form::stack()
                    .gap(px(2.))
                    .flex_none()
                    .child(totals)
                    .when(width < 950., |s| s.child(small(tr(reason)).truncate())),
            )
            .child(controls)
    }
}
