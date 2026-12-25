use super::*;
use crate::ui::components::text_preview::{Selection, TextAction};

#[derive(Clone)]
struct SourceView {
    file: usize,
    page: usize,
    preview: gpui::EntityId,
    stamp: Stamp,
}

pub(super) fn bind(
    preview: &gpui::Entity<TextPreview>,
    file: usize,
    page: usize,
    doc: &Review,
    cx: &mut Context<Panel>,
) {
    let owner = cx.weak_entity();
    let source = SourceView {
        file,
        page,
        preview: preview.entity_id(),
        stamp: doc.stamp.clone(),
    };
    preview.update(cx, |text, _| {
        text.on_selection(move |action, selection, w, cx| {
            let _ = owner.update(cx, |panel, cx| {
                panel.selection_action(source.clone(), selection, action, w, cx);
            });
        });
    });
}

impl Panel {
    pub(super) fn use_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.locations[self.active].text.clone() {
            text.update(cx, |v, cx| v.dispatch(TextAction::Mark, w, cx));
        }
    }

    fn current_selection(
        &self,
        source: &SourceView,
        selection: &Selection,
        action: TextAction,
        w: &Window,
        cx: &App,
    ) -> bool {
        if self.page != Page::Review
            || self.applying
            || self.active != source.file
            || (self.compact_list && review::compact(w))
            || (action != TextAction::Copy && (self.after || self.task.is_some()))
        {
            return false;
        }
        let Some(place) = self.locations.get(source.file) else {
            return false;
        };
        let Some(file) = self.batch.as_ref().and_then(|b| b.files.get(source.file)) else {
            return false;
        };
        place.page == source.page
            && file.output.is_none()
            && !file.pending()
            && self
                .document()
                .is_some_and(|doc| doc.picture.is_none() && doc.stamp == source.stamp)
            && place.text.as_ref().is_some_and(|text| {
                text.entity_id() == source.preview && text.read(cx).snapshot() == *selection
            })
    }

    fn selection_action(
        &mut self,
        source: SourceView,
        selection: Selection,
        action: TextAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.current_selection(&source, &selection, action, w, cx) {
            return;
        }
        if selection.range.is_empty() {
            if action != TextAction::Copy {
                self.note = Some("red-word-select");
                cx.notify();
            }
            return;
        }
        let path = self.sources[source.file].path.clone();
        let stamp = source.stamp.clone();
        let mark = (action == TextAction::Mark).then(|| {
            let token = Uuid::new_v4();
            self.pending_mark = Some(token);
            cx.notify();
            token
        });
        #[cfg(test)]
        let gate = mark.and_then(|_| self.mark_gate.take());
        let check = cx.background_spawn(async move {
            #[cfg(test)]
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            stamp.checked(&path).is_ok()
        });
        cx.spawn_in(w, async move |this, cx| {
            let unchanged = check.await;
            let _ = this.update_in(cx, |panel, w, cx| {
                // Retire only this request, even if its selection has since expired.
                if let Some(token) = mark {
                    if panel.pending_mark != Some(token) {
                        return;
                    }
                    panel.pending_mark = None;
                    cx.notify();
                }
                // Native menus can restore focus while the source check is running.
                if !panel.current_selection(&source, &selection, action, w, cx) {
                    return;
                }
                let i = source.file;
                let file = &mut panel.batch.as_mut().unwrap().files[i];
                if !unchanged {
                    file.invalidate(CHANGED);
                    panel.locations[i] = FileView::default();
                    panel.reset();
                    cx.notify();
                    return;
                }
                let doc = file.pages[source.page].as_mut().unwrap();
                let range = selection.range;
                match action {
                    TextAction::Copy => {
                        let preview = panel.locations[i].text.clone().unwrap();
                        preview.update(cx, |v, cx| v.copy(false, cx));
                    }
                    TextAction::Mark => match doc.mark_selection(range) {
                        Ok(id) => {
                            panel.note = None;
                            panel.locations[i]
                                .scroll
                                .scroll_to_item(id, gpui::ScrollStrategy::Center);
                            panel.locate(id, cx);
                        }
                        Err(note) => panel.note = Some(note),
                    },
                    TextAction::Phrase => {
                        if let Some(phrase) = doc
                            .text
                            .get(range)
                            .filter(|s| !s.contains(['\n', '\r', '\t']))
                        {
                            panel.query = phrase.to_owned().into();
                            panel.matches.clear();
                            panel.matches.show_scan_counts = false;
                            panel.matches.mode = SearchMode::Plain;
                            panel.note = None;
                            panel.compact_list = review::compact(w);
                            panel.search_hidden = false;
                            panel.focus_field(Field::AddMatches, w, cx);
                        } else {
                            panel.note = Some("red-word-select");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
