use super::*;
use crate::content::Kind;
use crate::history::history_date;
use crate::onboarding::Entry;
use crate::platform::shelf::{Edge, Placement};
use crate::ui::components::button::{Control, icon_button as control};
use crate::ui::components::edge_handle::{self, Direction};
use crate::{i18n, open_shelf, preview, shelf};
use gpui::{Anchor, Animation, ElementId, anchored};

fn popup_control(
    label: &'static str,
    path: &'static str,
    cx: &Context<ShelfWindow>,
    open: fn(&mut ShelfWindow, Bounds<Pixels>, &mut Window, &mut Context<ShelfWindow>),
) -> Div {
    let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
    let anchor = bounds.clone();
    div()
        .flex_none()
        .on_children_prepainted(move |children, _, _| anchor.set(children[0]))
        .child(
            control(label, path).on_click(
                cx.listener(move |this, _, window, cx| open(this, bounds.get(), window, cx)),
            ),
        )
}

pub(crate) struct MissingTooltip;

impl Render for MissingTooltip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::window(window);
        div()
            .rounded(px(7.))
            .shadow_md()
            .px_2()
            .py_1()
            .bg(rgb(colors.text))
            .text_color(rgb(colors.background))
            .text_size(px(12.))
            .child(tr("missing"))
    }
}

impl ShelfWindow {
    fn show_actions(
        &mut self,
        button: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_popup(ShelfMenu::Actions, button, window, cx);
    }

    fn show_sort(&mut self, button: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_popup(ShelfMenu::Sort, button, window, cx);
    }

    fn open_popup(
        &mut self,
        kind: ShelfMenu,
        button: Bounds<Pixels>,
        _window: &Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        if let Some(dismissal) = macos::menu::popup(
            kind,
            &self.menu_state(),
            button,
            _window,
            cx,
            menu::Command::run,
        ) {
            self.menu_dismissal = Some(dismissal);
            return;
        }
        self.all_shelves = false;
        #[cfg(target_os = "linux")]
        {
            let owner = cx.weak_entity();
            if crate::platform::menu::shelf(
                kind,
                &self.menu_state(),
                self.motion.is_some(),
                _window,
                cx,
                move |command, window, cx| {
                    let _ = owner.update(cx, |shelf, cx| command.run(shelf, button, window, cx));
                },
            ) {
                self.popup = None;
                return;
            }
        }
        self.popup = self.popup.is_none().then_some((kind, button));
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    fn consumed_by_menu(&mut self) -> bool {
        self.menu_dismissal
            .take()
            .is_some_and(macos::menu::Dismissal::consumed)
    }

    fn menu(
        &self,
        (kind, button): (ShelfMenu, Bounds<Pixels>),
        colors: Palette,
        viewport: Size<Pixels>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let row = |label: &'static str, path: &str| {
            let title = if label == "menu-copy" {
                self.copy_label()
            } else {
                tr(label)
            };
            target(label)
                .debug_selector(move || label.to_owned())
                .aria_label(title.clone())
                .cursor_pointer()
                .flex()
                .items_center()
                .when(i18n::rtl(), |row| row.flex_row_reverse())
                .h(px(30.))
                .px_2()
                .rounded(px(8.))
                .hover(|s| s.bg(rgba(colors.hover)))
                .gap_2()
                .child(icon(path, 15., colors.secondary))
                .child(div().min_w_0().flex_1().truncate().child(title))
        };
        let item = |(action, label): (ShelfAction, &'static str)| {
            row(label, action.icon_path())
                .when(action.checked(self.shelf.sort), |s| {
                    s.child(div().debug_selector(|| "sort-check".to_owned()).child(icon(
                        "M5 12l5 5L20 6",
                        14.,
                        colors.focus,
                    )))
                })
                .on_click(cx.listener(move |this, _, window, cx| this.perform(action, window, cx)))
                .into_any_element()
        };
        let back = kind == ShelfMenu::AllActions;
        let mut rows = Vec::new();
        if kind != ShelfMenu::Sort && !self.shelf.items.is_empty() {
            let next = if back {
                ShelfMenu::Actions
            } else {
                ShelfMenu::AllActions
            };
            rows.push(
                row("menu-all", if back != i18n::rtl() { LEFT } else { RIGHT })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.popup = Some((next, button));
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        match kind {
            ShelfMenu::Sort => rows.extend(ShelfAction::sort_options().map(item)),
            ShelfMenu::AllActions => {
                let mut groups =
                    ShelfAction::all_actions(true, self.has_video(), false, Vec::new());
                self.media_types().filter(&mut groups);
                for group in groups {
                    rows.push(
                        div()
                            .px_2()
                            .py_1()
                            .text_size(px(11.))
                            .text_color(rgb(colors.secondary))
                            .child(tr(group.title))
                            .into_any_element(),
                    );
                    rows.extend(group.items.into_iter().map(item));
                }
            }
            ShelfMenu::Actions => {
                let can_transfer = self.can_transfer();
                let available = self.shelf.items.iter().any(Item::available);
                let has_files = self.shelf.available_files().next().is_some();
                rows.extend(
                    ShelfAction::menu(self.shelf.items.is_empty(), self.expanded)
                        .into_iter()
                        .filter(|(action, _)| match action {
                            ShelfAction::CopyText => has_files,
                            ShelfAction::GetInfo | ShelfAction::Copy => available,
                            ShelfAction::Transfer(_) => can_transfer,
                            ShelfAction::RenameFiles | ShelfAction::Trash => {
                                can_transfer && !self.has_managed()
                            }
                            _ => true,
                        })
                        .map(item),
                );
                if self.can_onboarding() {
                    rows.push(
                        row("tour-replay", INFO)
                            .on_click(cx.listener(|v, _, w, cx| v.open_tour(Entry::Quick, w, cx)))
                            .into_any_element(),
                    );
                }
                if self.motion.is_some() {
                    rows.push(
                        row("snap-edge", "M3 4h18v16H3zM7 4v16m9-12-4 4 4 4")
                            .on_click(cx.listener(|this, _, _, cx| this.dock_to_edge(cx)))
                            .into_any_element(),
                    );
                }
            }
        }
        let width = px(if self.expanded { 250. } else { 184. });
        let height = px(if self.expanded { 254. } else { 150. });
        let menu = target(if back { "all-actions" } else { "actions" })
            .w(width.min(viewport.width - px(14.)))
            .p_1()
            .rounded(px(13.))
            .bg(rgb(colors.surface))
            .shadow_lg()
            .border_1()
            .border_color(rgba(colors.border))
            .max_h(height.min(viewport.height - px(14.)))
            .overflow_y_scroll()
            .children(rows)
            .when(kind == ShelfMenu::Actions && !self.expanded, |el| {
                el.children(self.history_menu(colors, cx))
            });
        let menu = match kind {
            ShelfMenu::Sort => {
                let (corner, anchor) = if i18n::rtl() {
                    (Anchor::BottomLeft, Anchor::TopLeft)
                } else {
                    (Anchor::BottomRight, Anchor::TopRight)
                };
                anchored()
                    .anchor(anchor)
                    .attach(button, corner)
                    .snap_to_window_with_margin(px(7.))
                    .child(menu)
                    .into_any_element()
            }
            ShelfMenu::Actions | ShelfMenu::AllActions => menu
                .absolute()
                .when(self.expanded && i18n::rtl(), |s| s.left(px(7.)))
                .when(!self.expanded || !i18n::rtl(), |s| s.right(px(7.)))
                .with_animation("menu", motion(120), |el, t| {
                    el.opacity(t).top(px(37. + 4. * t))
                })
                .into_any_element(),
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.popup = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(menu)
    }

    fn history_menu(&self, colors: Palette, cx: &Context<Self>) -> Option<Div> {
        let entries: Vec<_> = recovery::recent(cx).collect();
        let pins = recovery::pins(cx);
        if entries.is_empty() && pins.is_empty() {
            return None;
        }
        let pinned = !pins.is_empty();
        let limit = if self.all_shelves {
            entries.len()
        } else {
            recovery::RECENT
        };
        let row = |id: ElementId, label: String, path: &str| {
            target(id)
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded(px(8.))
                .hover(|s| s.bg(rgba(colors.hover)))
                .child(icon(path, 15., colors.secondary))
                .child(div().min_w_0().truncate().child(label))
        };
        let section = |key| {
            div()
                .px_2()
                .py_1()
                .text_size(px(11.))
                .text_color(rgb(colors.secondary))
                .child(tr(key))
        };
        let menu = div()
            .border_t_1()
            .border_color(rgba(colors.border))
            .when(i18n::rtl(), |s| s.text_right())
            .when(pinned, |el| el.child(section("pinned-shelves")))
            .children(pins.into_iter().enumerate().map(|(index, entry)| {
                let id = entry.id;
                row(("pin", index).into(), entry.title.clone(), PIN)
                    .child(
                        div()
                            .ml_auto()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(rgb(colors.secondary))
                            .child(entry.pin_subtitle(history_date)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.popup = None;
                        cx.defer(move |cx| recovery::open_pin(id, cx));
                        cx.notify();
                    }))
            }));
        if entries.is_empty() {
            return Some(menu);
        }
        Some(
            menu.when(pinned, |el| {
                el.child(div().border_t_1().border_color(rgba(colors.border)))
            })
            .child(section(if self.all_shelves {
                "all-shelves"
            } else {
                "recent-shelves"
            }))
            .children(
                entries
                    .iter()
                    .take(limit)
                    .enumerate()
                    .map(|(index, entry)| {
                        row(("history", index).into(), entry.title.clone(), HISTORY).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.popup = None;
                                cx.defer(move |cx| recovery::reopen(index, cx));
                                cx.notify();
                            }),
                        )
                    }),
            )
            .child(
                row(
                    "history-more".into(),
                    tr(if self.all_shelves {
                        "clear-history"
                    } else {
                        "all-shelves"
                    }),
                    if self.all_shelves { TRASH } else { STACK },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.all_shelves {
                        recovery::clear(cx);
                        this.popup = None;
                    } else {
                        this.all_shelves = true;
                    }
                    cx.notify();
                })),
            ),
        )
    }

    fn compact(&self, colors: Palette, cx: &Context<Self>) -> Div {
        let items = &self.shelf.items;
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(self.grip.clone())
            .when(self.settings.pinned, |s| {
                s.child(
                    div()
                        .absolute()
                        .top(px(18.))
                        .child(icon(PIN, 14., colors.secondary)),
                )
            })
            .child(
                div().absolute().left(px(7.)).top(px(7.)).child(
                    control("close-shelf", "M6.5 6.5l11 11M6.5 17.5l11-11")
                        .on_click(|_, window, cx| close_panel(window, cx)),
                ),
            );

        if let Some(item) = items
            .iter()
            .rev()
            .find(|i| i.available())
            .or_else(|| items.last())
        {
            let panel = panel
                .when(self.retry.is_some() && self.running.is_none(), |s| {
                    s.child(
                        target("retry-archive")
                            .absolute()
                            .top(px(13.))
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(theme::PRIMARY))
                            .text_color(rgb(theme::ON_PRIMARY))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .child(tr("arc-retry"))
                            .on_click(cx.listener(|_, _, window, cx| {
                                archive::ui::open(window, false, true, cx)
                            })),
                    )
                })
                .child(
                    popup_control("shelf-actions", "m6 9 6 6 6-6", cx, Self::show_actions)
                        .absolute()
                        .right(px(7.))
                        .top(px(7.)),
                );
            if self.outgoing.is_some() {
                return panel.child(div().absolute().top(px(50.)).child(blurred(item, 86.)));
            }
            let pill = target("review")
                .track_focus(&self.review_focus)
                .absolute()
                .bottom(px(9.))
                .max_w(px(174.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .px(px(10.))
                .h(px(28.))
                .font_weight(FontWeight::MEDIUM)
                .hover(|s| s.bg(rgba(colors.hover)));

            panel
                .child(stack(item, items.len(), Batch::for_drag(&self.shelf)))
                .child(
                    Control::action(
                        pill.aria_label(tr("review"))
                            .bg(rgba(colors.control))
                            .gap(px(2.))
                            .text_size(px(12.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .child(self.title.clone()),
                            )
                            .when(i18n::rtl(), |row| row.flex_row_reverse())
                            .child(icon(
                                if i18n::rtl() { LEFT } else { RIGHT },
                                12.,
                                colors.secondary,
                            )),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
                )
        } else {
            #[cfg(not(target_os = "macos"))]
            let panel = panel.child(
                popup_control("shelf-actions", "m6 9 6 6 6-6", cx, Self::show_actions)
                    .absolute()
                    .right(px(7.))
                    .top(px(7.)),
            );
            panel.child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(colors.disabled))
                    .max_w(px(174.))
                    .text_center()
                    .line_height(px(19.))
                    .child(tr("drop-files")),
            )
        }
    }

    fn entry(
        &self,
        colors: Palette,
        index: usize,
        item: &Item,
        batch: &Batch,
        cx: &Context<Self>,
    ) -> Control {
        let dragging = self
            .outgoing
            .as_ref()
            .is_some_and(|paths| paths.contains(&item.path));
        let side = if self.grid { 54. } else { 34. };
        let missing = item.availability == shelf::Availability::Unavailable;
        let row = target(("item", index))
            .track_focus(&self.item_focus[index])
            .flex_none()
            .debug_selector(move || format!("shelf-item-{index}"))
            .aria_label(item.label())
            .aria_selected(item.selected)
            .when(missing, |row| {
                row.opacity(0.52)
                    .tooltip(|_, cx| cx.new(|_| MissingTooltip).into())
            })
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(10.))
            .p_2()
            .when(self.grid, |s| {
                s.flex_col().w(px(94.)).h(px(96.)).justify_center()
            })
            .when(!self.grid, |s| {
                s.w_full()
                    .h(px(49.))
                    .when(i18n::rtl(), |row| row.flex_row_reverse())
            })
            .when(item.selected, |s| s.bg(rgba(colors.selected)))
            .when(!item.selected, |s| s.hover(|s| s.bg(rgba(colors.hover))))
            .child(
                div()
                    .w(px(side))
                    .flex()
                    .justify_center()
                    .child(if dragging {
                        blurred(item, side)
                    } else {
                        preview::item_preview(item, side)
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .max_w_full()
                    .when(dragging, |s| s.invisible())
                    .when(!self.grid, |s| {
                        s.flex_1().when(i18n::rtl(), |s| s.text_right())
                    })
                    .child(
                        div()
                            .truncate()
                            .text_ellipsis_middle()
                            .when(missing, |s| s.line_through())
                            .child(item.label()),
                    )
                    .when(!self.grid, |s| {
                        s.child(
                            div()
                                .truncate()
                                .text_ellipsis_start()
                                .text_size(px(11.))
                                .text_color(rgb(colors.secondary))
                                .child(match item.content {
                                    Kind::Text => tr("clipboard-text"),
                                    Kind::Link => tr("clipboard-link"),
                                    Kind::Image => tr("clipboard-image"),
                                    Kind::External => item
                                        .path
                                        .parent()
                                        .unwrap_or(&item.path)
                                        .display()
                                        .to_string(),
                                }),
                        )
                    }),
            )
            .when(!self.grid && !dragging, |s| {
                s.child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(rgb(colors.secondary))
                        .child(if item.available() {
                            item.bytes.map(file_size).unwrap_or_else(|| tr("folder"))
                        } else {
                            "—".into()
                        }),
                )
            })
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                let Some(item) = this.shelf.items.get_mut(index) else {
                    return;
                };
                #[cfg(target_os = "macos")]
                if event.click_count() == 2 && item.available() {
                    macos::interaction::file_click(vec![item.path.clone()], cx);
                }
                #[cfg(target_os = "linux")]
                if event.click_count() == 2 && item.available() && !item.content.managed() {
                    Self::file_click(vec![item.path.clone()], cx);
                }
                let keys = event.modifiers();
                if keys.shift || keys.control || keys.platform {
                    item.selected = !item.selected;
                } else {
                    for (i, item) in this.shelf.items.iter_mut().enumerate() {
                        item.selected = i == index;
                    }
                }
                this.shelf.cleared = this.shelf.selection_count() == 0;
                cx.notify();
            }));
        if !item.available() {
            return Control::action(row.cursor_pointer());
        }
        let paths = if item.selected {
            batch.clone()
        } else {
            Batch::new(vec![item.source()])
        };
        Control::action(draggable(row, paths))
    }

    fn expanded(&mut self, colors: Palette, cx: &Context<Self>) -> Div {
        let selected = self.shelf.selection_count();
        let eligible = self.shelf.items.iter().filter(|i| i.available());
        let total = eligible.clone().count();
        let checked = eligible.filter(|i| i.selected).count();
        let selection = crate::ui::components::form::Selection::new(checked, total)
            .with_hidden(selected > 0)
            .controls("bulk-shelf", cx, |v, all, _| v.shelf.set_selection(all));
        let count = self.shelf.items.len();
        self.item_focus
            .resize_with(count, || cx.focus_handle().tab_stop(true));
        let batch = Batch::for_drag(&self.shelf);
        let available = batch.len();
        let modes = div()
            .flex()
            .rounded_full()
            .p(px(2.))
            .bg(rgba(colors.control))
            .children(
                [
                    (true, "grid", GRID),
                    (false, "list", "M4 6h1m4 0h11M4 12h1m4 0h11M4 18h1m4 0h11"),
                ]
                .map(|(grid, label, path)| {
                    let active = self.grid == grid;
                    Control::action(
                        target(label)
                            .aria_label(tr(label))
                            .aria_selected(active)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(32.))
                            .h(px(26.))
                            .rounded_full()
                            .when(active, |s| s.bg(rgb(colors.segment)).shadow_sm())
                            .when(!active, |s| s.hover(|s| s.bg(rgba(colors.hover))))
                            .child(icon(
                                path,
                                15.,
                                if active {
                                    colors.text
                                } else {
                                    colors.secondary
                                },
                            )),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.grid = grid;
                        cx.notify();
                    }))
                }),
            );
        let mut subtitle = Vec::new();
        if self.title != self.shelf.default_name() {
            subtitle.push(counted("item-count", count));
        }
        if let Some(size) = self.shelf.total_size() {
            subtitle.push(file_size(size));
        }
        let header = div()
            .flex()
            .when(i18n::rtl(), |row| row.flex_row_reverse())
            .items_center()
            .gap_2()
            .child(
                control("collapse", if i18n::rtl() { RIGHT } else { LEFT })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(i18n::rtl(), |s| s.text_right())
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(self.title.clone()),
                    )
                    .when(!subtitle.is_empty(), |s| {
                        s.child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(colors.secondary))
                                .child(subtitle.join(" · ")),
                        )
                    }),
            )
            .when(!self.shelf.items.is_empty() && !self.shelf.cleared, |bar| {
                bar.child(
                    control("flow-library", ShelfAction::Flow(None).icon_path()).on_click(
                        cx.listener(|s, _, w, cx| s.perform(ShelfAction::Flow(None), w, cx)),
                    ),
                )
            })
            .child(popup_control("settings", SLIDERS, cx, Self::show_settings))
            .child(popup_control(
                "sort-by",
                "M7 20V4m-4 4 4-4 4 4M17 4v16m-4-4 4 4 4-4",
                cx,
                Self::show_sort,
            ))
            .child(modes);
        let entries = div()
            .id(if self.grid { "grid" } else { "list" })
            .debug_selector(|| "shelf-entries".to_owned())
            .flex_1()
            .min_h_0()
            .flex()
            .when(self.grid, |s| s.flex_wrap())
            .when(!self.grid, |s| s.flex_col())
            .overflow_y_scroll()
            .track_scroll(&self.item_scroll)
            .children(
                self.shelf
                    .items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| self.entry(colors, index, item, &batch, cx)),
            );
        let export_text = if available == 0 {
            colors.disabled
        } else {
            colors.text
        };
        let export = target("export")
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_full()
            .bg(rgba(colors.control))
            .when(available > 0, |s| s.hover(|s| s.bg(rgba(colors.hover))))
            .text_color(rgb(export_text))
            .child(icon(
                "M14 5h5v5M19 5 9 15M10 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4",
                15.,
                export_text,
            ))
            .child(if self.shelf.cleared {
                tr("flow-empty")
            } else if available == 0 {
                tr("missing")
            } else if selected == 0 && available < count {
                format!("{} ({available})", tr("drag-files"))
            } else if selected == 0 {
                format!("{} ({count})", tr("drag-all"))
            } else {
                counted("drag-selected", available)
            });
        let footer = div()
            .flex()
            .when(i18n::rtl(), |row| row.flex_row_reverse())
            .items_center()
            .justify_between()
            .pt_2()
            .border_t_1()
            .border_color(rgba(colors.border))
            .child(
                Control::action(
                    target("remove")
                        .debug_selector(|| "qa-footer-remove".to_owned())
                        .cursor_pointer()
                        .text_color(rgb(colors.secondary))
                        .hover(|s| s.text_color(rgb(colors.danger)))
                        .child(tr(if selected == 0 {
                            "clear"
                        } else {
                            "remove-selected"
                        })),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if selected == 0 {
                        this.shelf.items.clear();
                    } else {
                        this.shelf.remove_selection();
                    }
                    this.refresh_title(window, cx);
                    if this.shelf.items.is_empty() {
                        this.toggle(window, cx);
                    } else {
                        cx.notify();
                    }
                })),
            )
            .child(draggable(export, batch));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p(px(10.))
            .child(header)
            .child(selection)
            .child(entries)
            .child(footer)
    }

    fn content(
        &mut self,
        colors: Palette,
        previous: Option<f32>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let expanded = if previous.is_some() && !self.shelf.items.is_empty() {
            !self.expanded
        } else {
            self.expanded
        };
        let content = if expanded {
            self.expanded(colors, cx)
        } else {
            self.compact(colors, cx)
        };
        content
            .when_some(previous, |s, _| {
                let size = panel_size(expanded);
                s.flex_none().w(size.width - px(2.)).h(size.height - px(2.))
            })
            .with_animation(
                if expanded { "expand" } else { "compact" },
                motion(170),
                move |el, t| el.opacity(previous.unwrap_or(t)),
            )
    }

    pub(super) fn dock_to_edge(&mut self, cx: &mut Context<Self>) {
        self.popup = None;
        if let Some(motion) = &mut self.motion {
            motion.place(Placement::Dock, cx);
            cx.notify();
        }
    }

    #[cfg(target_os = "linux")]
    fn file_click(paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        use settings::click::FileClick;
        match cx
            .try_global::<settings::profile::Profile>()
            .map(|p| p.options.file_click)
            .unwrap_or_default()
        {
            FileClick::Reveal => Self::show_files(paths, cx),
            FileClick::Open => {
                for path in paths {
                    cx.open_with_system(&path);
                }
            }
            FileClick::None => {}
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn stack_click(&self, cx: &mut Context<Self>) {
        if !self.has_managed() {
            Self::file_click(
                self.shelf
                    .batch_items()
                    .map(|item| item.path.clone())
                    .collect(),
                cx,
            );
        }
    }

    fn begin_move(
        &mut self,
        _event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        let prefs = crate::settings::interaction::Interaction::get(cx);
        if self.action_panel.is_none() && _event.click_count == 2 {
            let body = Bounds::new(Default::default(), window.viewport_size()).inset(px(12.));
            if !self.expanded && !self.shelf.items.is_empty() && body.contains(&_event.position) {
                #[cfg(target_os = "macos")]
                self.perform(ShelfAction::Reveal, window, cx);
                #[cfg(target_os = "linux")]
                self.stack_click(cx);
                return;
            }
            #[cfg(target_os = "macos")]
            let border = prefs.map(|p| p.border).unwrap_or_default();
            #[cfg(target_os = "linux")]
            let border = cx
                .try_global::<settings::profile::Profile>()
                .map(|p| p.options.border_click)
                .unwrap_or_default();
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if cfg!(target_os = "macos") || !body.contains(&_event.position) {
                use crate::settings::click::BorderClick;
                match border {
                    BorderClick::Edge => self.dock_to_edge(cx),
                    BorderClick::Corner => {
                        if let Some(motion) = &mut self.motion {
                            motion.place(Placement::Corner, cx);
                        }
                    }
                    BorderClick::None => {}
                }
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            if !body.contains(&_event.position) {
                self.dock_to_edge(cx);
            }
            return;
        }
        #[cfg(target_os = "macos")]
        let align = prefs.is_some_and(|p| p.align) && !_event.modifiers.platform;
        #[cfg(not(target_os = "macos"))]
        let align = false;
        if let Some(motion) = &mut self.motion {
            motion.drag(align, window, cx);
        }
        if self.action_panel.is_none() && !self.expanded {
            self.grip.update(cx, Grip::press);
        }
        #[cfg(not(test))]
        if self.motion.is_none() {
            window.start_window_move();
        }
        #[cfg(test)]
        {
            // GPUI's test window does not implement start_window_move.
            let _ = window;
            self.move_requests += 1;
        }
    }
}

impl Render for ShelfWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::window(_window);
        if let Some(edge) = self.dock.edge() {
            let direction = match edge {
                Edge::Left => Direction::Right,
                Edge::Right => Direction::Left,
                Edge::MinY if cfg!(target_os = "macos") => Direction::Up,
                Edge::MaxY if !cfg!(target_os = "macos") => Direction::Up,
                _ => Direction::Down,
            };
            return div()
                .id("docked-shelf")
                .size_full()
                .child(edge_handle::handle(
                    direction,
                    self.title.clone(),
                    self.settings.accent(),
                    colors,
                    cx.listener(|this, _, w, cx| {
                        if let Some(motion) = &mut this.motion {
                            motion.drag(false, w, cx);
                        }
                    }),
                ));
        }
        let previous = self
            .motion
            .as_ref()
            .and_then(|motion| motion.previous_opacity(_window));
        let panel = colors.shelf(self.settings.accent());
        // The translucent rim needs the form color underneath, including at the corners.
        let surface = div()
            .size_full()
            .bg(rgb(colors.surface))
            .rounded(px(RADIUS))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(colors.border))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::begin_move));
        let viewport = _window.viewport_size();
        let resizing = self.motion.as_ref().is_some_and(|motion| motion.resizing());
        let constrained = (viewport.width + px(1.) < self.requested.width
            || viewport.height + px(1.) < self.requested.height)
            && !resizing;
        let fixed = |el: Div| {
            el.flex_none()
                .w(self.requested.width - px(2.))
                .h(self.requested.height - px(2.))
        };
        // Start the demonstration only after the native host has taken its final size.
        if let Some(panel) = &self.action_panel
            && !(resizing && self.onboarding().is_some() && viewport != self.requested)
        {
            let surface = surface
                .id("action-shelf")
                .when(self.onboarding().is_some(), |s| {
                    s.on_drop(cx.listener(|this, paths: &ExternalPaths, w, cx| {
                        this.dropped(paths.paths(), w, cx);
                    }))
                });
            if constrained && !panel.scrolls_body {
                return surface
                    .overflow_scroll()
                    .child(fixed(div()).child(panel.view.clone()));
            }
            // Only a transient width needs overriding. At rest the native
            // viewport controls layout, including the wrapping inline picker.
            return surface
                .when(resizing && viewport.width != self.requested.width, |el| {
                    el.w(self.requested.width)
                })
                .child(panel.view.clone());
        }
        if let Some(dialog) = &self.transfer_dialog {
            return surface
                .id("transfer-shelf")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(transfer::Dialog::key))
                .when(constrained, |el| el.overflow_scroll())
                .child(dialog.render(colors, cx).when(constrained, fixed));
        }
        #[cfg(target_os = "macos")]
        let surface = surface.capture_any_mouse_down(cx.listener(|this, _, _, cx| {
            if this.consumed_by_menu() {
                cx.stop_propagation();
            }
        }));
        // Expanded shelves can shrink the scrolling item area between the
        // header and footer. Keep the outer fallback for narrow displays.
        let outer_scroll = constrained
            && (!self.expanded
                || viewport.width + px(1.) < self.requested.width
                || viewport.height < panel_size(false).height);
        surface
            .id("shelf")
            .track_focus(&self.focus)
            .flex()
            .items_center()
            .justify_center()
            .bg(panel.fill)
            .border_color(panel.border)
            .text_color(rgb(colors.text))
            .text_size(px(13.))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.grip.update(cx, |grip, cx| grip.hover(*hovered, cx));
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.grip.update(cx, Grip::release);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.grip.update(cx, Grip::release);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if !this.expanded {
                        this.show_actions(Bounds::new(event.position, Size::default()), window, cx);
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.editor.is_some() {
                    return;
                }
                let key = &event.keystroke;
                if key.key == "tab"
                    && key.modifiers.number_of_modifiers() == u8::from(key.modifiers.shift)
                {
                    crate::ui::components::form::tab(key.modifiers.shift, window, cx);
                    if let Some(index) = this
                        .item_focus
                        .iter()
                        .position(|item| item.is_focused(window))
                    {
                        this.item_scroll.scroll_to_item(index);
                    }
                } else if key.key == "escape" {
                    #[cfg(target_os = "macos")]
                    if this.consumed_by_menu() {
                        cx.stop_propagation();
                        return;
                    }
                    if let Some((kind, button)) = this.popup.take() {
                        if kind == ShelfMenu::AllActions {
                            this.popup = Some((ShelfMenu::Actions, button));
                        }
                        cx.stop_propagation();
                        cx.notify();
                    } else if this.expanded {
                        this.toggle(window, cx);
                    }
                } else if key.modifiers.number_of_modifiers() == 1
                    && (key.modifiers.platform || key.modifiers.control)
                {
                    #[cfg(target_os = "macos")]
                    if key.modifiers.platform && macos::menu::dispatch_shortcut(&key.key, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    match key.key.as_str() {
                        "v" => this.perform(ShelfAction::Paste, window, cx),
                        "c" => this.perform(ShelfAction::Copy, window, cx),
                        "n" => cx.defer(open_shelf),
                        #[cfg(not(target_os = "macos"))]
                        "," => crate::settings::preferences::open(cx),
                        "w" => close_panel(window, cx),
                        "q" if key.modifiers.platform => cx.quit(),
                        _ => {}
                    }
                }
            }))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(rgb(colors.focus)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.dropped(paths.paths(), window, cx);
            }))
            .when(outer_scroll, |el| {
                el.overflow_scroll().justify_start().items_start()
            })
            .child(if outer_scroll {
                fixed(div())
                    .child(self.content(colors, previous, cx))
                    .into_any_element()
            } else {
                self.content(colors, previous, cx).into_any_element()
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(RADIUS - 1.))
                    .drag_over::<ExternalPaths>(move |s, _, _, _| {
                        s.border_2().border_color(rgb(colors.focus))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(RADIUS - 1.))
                    .border_2()
                    .border_color(rgb(colors.focus))
                    .with_animation(
                        "opening",
                        Animation::new(Duration::from_millis(780)),
                        |el, t| el.opacity(0.68 * ((1. - t) * 3.).min(1.)),
                    ),
            )
            .when_some(self.popup, |el, popup| {
                el.child(self.menu(popup, colors, _window.viewport_size(), cx))
            })
            .when_some(self.editor.clone(), |el, editor| el.child(editor))
    }
}

#[gpui::test]
fn pin_section_only_appears_for_saved_pins(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|c| recovery::install(c, dir.path().join("history.json")));
    let (view, panel) = cx.add_window_view(ShelfWindow::new);
    let path = tempfile::NamedTempFile::new().unwrap();
    panel.update(|w, c| {
        view.update(c, |v, c| {
            v.collect(&[path.path().to_owned()], w, c);
            assert!(v.history_menu(Palette::window(w), c).is_none());
            for pinned in [true, false] {
                v.apply_settings(
                    Settings {
                        pinned,
                        ..v.settings.clone()
                    },
                    w,
                    c,
                );
                assert_eq!(v.history_menu(Palette::window(w), c).is_some(), pinned);
                assert_eq!(recovery::pins(c).len(), usize::from(pinned));
                assert_eq!(recovery::recent(c).count(), 0);
            }
        })
    });
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn double_click_reveals_only_external_shelf_files(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseDownEvent, MouseUpEvent, size};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sample.txt");
    std::fs::write(&file, "example").unwrap();
    cx.update(|cx| {
        crate::app::install_profile(dir.path(), "en", cx);
        cx.set_global(RevealRequests(Vec::new()));
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.simulate_resize(size(px(400.), px(304.)));
    owner.update_in(w, |view, _, cx| {
        view.shelf.add(std::slice::from_ref(&file));
        view.shelf.apply_scan(view.shelf.scan()());
        view.expanded = true;
        cx.notify();
    });
    let double = |w: &mut gpui::VisualTestContext, position| {
        w.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        });
        w.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        });
        w.run_until_parked();
        w.update(|_, cx| std::mem::take(&mut cx.global_mut::<RevealRequests>().0))
    };
    for grid in [false, true] {
        owner.update(w, |v, cx| {
            v.grid = grid;
            cx.notify();
        });
        w.run_until_parked();
        let point = w.debug_bounds("shelf-item-0").unwrap().center();
        assert_eq!(double(w, point), std::slice::from_ref(&file));
    }
    owner.update(w, |v, cx| {
        v.expanded = false;
        cx.notify();
    });
    w.simulate_resize(panel_size(false));
    w.run_until_parked();
    let stack = w.debug_bounds("compact-stack").unwrap().center();
    assert_eq!(double(w, stack), std::slice::from_ref(&file));
    owner.update(w, |v, cx| {
        v.shelf.items[0].content = Kind::Text;
        cx.notify();
    });
    w.run_until_parked();
    assert!(double(w, stack).is_empty());
    owner.update(w, |v, cx| {
        v.expanded = true;
        cx.notify();
    });
    w.simulate_resize(size(px(400.), px(304.)));
    w.run_until_parked();
    let point = w.debug_bounds("shelf-item-0").unwrap().center();
    assert!(double(w, point).is_empty());
}
