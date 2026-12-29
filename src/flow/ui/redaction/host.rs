use super::*;

pub(super) struct Hosted(gpui::Entity<Panel>);
impl Render for Hosted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

impl Panel {
    pub(super) fn raise(&self, cx: &mut Context<Self>) {
        if let Some(window) = self.host {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, _| w.activate_window());
            });
        }
    }

    pub(super) fn open_review(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.opening || self.host.is_some() {
            return;
        }
        self.opening = true;
        let options = preview::options(w, cx);
        let panel = cx.entity();
        let parent = self.owner;
        let owner = parent.window_id();
        cx.defer(move |cx| {
            if panel.read(cx).owner.read(cx).is_err() {
                return;
            }
            let content = panel.clone();
            let opening = cx.open_window(options, move |w, cx| {
                preview::prepare(w, parent.into(), &tr("red-title"), cx);
                w.focus(&content.read(cx).focus.clone(), cx);
                let weak = content.downgrade();
                w.on_window_should_close(cx, move |w, cx| {
                    let _ = weak.update(cx, |v, cx| v.back(w, cx));
                    false
                });
                cx.new(|cx| {
                    let mut size = w.viewport_size();
                    cx.observe_window_bounds(w, move |host: &mut Hosted, w, cx| {
                        if w.viewport_size() == size {
                            return;
                        }
                        size = w.viewport_size();
                        host.0.update(cx, |panel, cx| {
                            if panel.page == Page::Review
                                && !panel.applying
                                && let Some(place) = panel.locations.get(panel.active)
                                && let Some(id) = place.active
                            {
                                place
                                    .scroll
                                    .scroll_to_item(id, gpui::ScrollStrategy::Center);
                                if !panel.after {
                                    panel.mark(false, true, cx)
                                }
                            }
                        });
                    })
                    .detach();
                    Hosted(content)
                })
            });
            cx.spawn(async move |cx| {
                let result = opening.await;
                cx.update(|cx| {
                    panel.update(cx, |v, _| v.opening = false);
                    let Ok(host) = result else {
                        panel.update(cx, |v, cx| {
                            v.note = Some("red-window-error");
                            cx.notify()
                        });
                        return;
                    };
                    if panel.read(cx).owner.read(cx).is_err() {
                        let _ = host.update(cx, |_, w, cx| preview::close(w, cx));
                        return;
                    }
                    let weak = panel.downgrade();
                    let close = cx.on_window_closed(move |cx, id| {
                        if id == host.window_id() {
                            // A removed window cannot run the stamp callback via update_in.
                            let _ = weak.update(cx, |v, cx| {
                                if v.host.is_some_and(|h| h.window_id() == id) {
                                    v.pending_mark = None;
                                    v.matches.clear();
                                    v.host = None;
                                    v._close = None;
                                    cx.notify();
                                }
                            });
                        } else if id == owner {
                            let _ = weak.update(cx, |v, _| v.progress.cancel.store(true, Relaxed));
                            cx.defer(move |cx| {
                                let _ = host.update(cx, |_, w, cx| preview::close(w, cx));
                            });
                        }
                    });
                    panel.update(cx, |v, cx| {
                        v.host = Some(host);
                        v._close = Some(close);
                        cx.notify();
                    });
                    let _ = host.update(cx, |_, w, _| w.activate_window());
                });
            })
            .detach();
        });
    }

    pub(super) fn close_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let finished = self
            .batch
            .as_ref()
            .is_some_and(|b| b.files.iter().any(|e| e.output.is_some()));
        self.batch = None;
        self.locations.clear();
        self.host = None;
        self._close = None;
        self.active = 0;
        self.page = Page::Setup;
        if self.matches.mode == SearchMode::Regex {
            self.query.clear();
            self.matches.mode = SearchMode::Plain;
        }
        self.reset();
        preview::close(w, cx);
        let owner = self.owner;
        let focus = self.focus.clone();
        cx.defer(move |cx| {
            let _ = owner.update(cx, |v, w, cx| {
                if finished {
                    v.restore_shelf(w, cx)
                } else {
                    w.focus(&focus, cx)
                }
                cx.notify()
            });
        });
    }
}
