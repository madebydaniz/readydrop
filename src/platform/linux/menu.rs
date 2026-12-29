use crate::{
    i18n::{self, tr},
    shelf::window::{
        ShelfAction, ShelfMenu,
        menu::{Command, MenuState},
    },
    ui::components::picker::choice_label,
};
use gpui::{App, Window};
use gtk::{Menu, MenuItem, prelude::*};
use std::{cell::Cell, rc::Rc, time::Duration};

struct Popup<T>(Rc<Cell<Option<T>>>);

impl<T: Copy + 'static> Popup<T> {
    fn item(&self, parent: &Menu, label: &str, value: T, checked: Option<bool>) -> MenuItem {
        let item = if let Some(active) = checked {
            let item = gtk::CheckMenuItem::with_label(label);
            item.set_active(active);
            item.upcast::<MenuItem>()
        } else {
            MenuItem::with_label(label)
        };
        let reply = self.0.clone();
        item.connect_activate(move |_| reply.set(Some(value)));
        parent.append(&item);
        item
    }
}

fn submenu(parent: &Menu, key: &str) -> Menu {
    let item = MenuItem::with_label(&tr(key));
    let child = Menu::new();
    item.set_submenu(Some(&child));
    parent.append(&item);
    child
}

fn separator(menu: &Menu) {
    if !menu.children().is_empty() {
        menu.append(&gtk::SeparatorMenuItem::new());
    }
}

fn show<T: Copy + 'static>(
    window: &Window,
    cx: &App,
    build: impl FnOnce(&Popup<T>, &Menu),
    apply: impl FnOnce(T, &mut Window, &mut App) + 'static,
) -> bool {
    if cx.is_test() || super::init_desktop().is_err() {
        return false;
    }
    let menu = Menu::new();
    let popup = Popup(Rc::new(Cell::new(None)));
    build(&popup, &menu);
    if i18n::rtl() {
        menu.set_direction(gtk::TextDirection::Rtl);
    }
    menu.show_all();
    // The trigger is a GPUI event, so there is no GDK event or widget to attach to.
    menu.popup_easy(0, gtk::current_event_time());
    if !menu.is_mapped() {
        return false;
    }
    let app = window.to_async(cx);
    app.spawn(async move |cx| {
        while menu.is_mapped() {
            if cx.update(|_, _| ()).is_err() {
                menu.popdown();
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            super::pump();
        }
        // GTK deactivates the menu before emitting activate. Dispatch once after the grab ends.
        if let Some(value) = popup.0.take() {
            let _ = cx.update(|w, cx| apply(value, w, cx));
        }
    })
    .detach();
    true
}

pub(crate) fn choose_value<T: Copy + PartialEq + 'static>(
    choices: &'static [(T, &'static str)],
    selected: T,
    apply: impl FnOnce(T, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> bool {
    show(
        window,
        cx,
        |popup, menu| {
            for (i, &(value, key)) in choices.iter().enumerate() {
                popup.item(menu, &choice_label(key), value, Some(value == selected));
                if value == selected {
                    menu.set_active(i as u32);
                }
            }
        },
        apply,
    )
}

pub(crate) fn shelf(
    kind: ShelfMenu,
    state: &MenuState<'_>,
    dock: bool,
    window: &Window,
    cx: &App,
    run: impl FnOnce(Command, &mut Window, &mut App) + 'static,
) -> bool {
    show(
        window,
        cx,
        |popup, menu| {
            let sort = |menu: &Menu| {
                for (command, key, checked) in Command::sort_items(state.sort) {
                    popup.item(menu, &tr(key), command, Some(checked));
                }
            };
            if kind == ShelfMenu::Sort {
                sort(menu);
                return;
            }
            if kind == ShelfMenu::Actions {
                if state.count > 0 && !state.managed {
                    popup.item(
                        menu,
                        &tr("video-reveal"),
                        Command::Shelf(ShelfAction::Reveal),
                        None,
                    );
                    separator(menu);
                }
                popup.item(menu, &tr("paste"), Command::Shelf(ShelfAction::Paste), None);
                if state.count > 0 {
                    popup.item(
                        menu,
                        &state.copy_label,
                        Command::Shelf(ShelfAction::Copy),
                        None,
                    );
                    if state.can_transfer {
                        for (action, key) in ShelfAction::TRANSFERS {
                            popup.item(menu, &tr(key), Command::Shelf(action), None);
                        }
                    }
                }
            }
            let groups = state.groups();
            if !groups.is_empty() {
                let all = if kind == ShelfMenu::AllActions {
                    menu.clone()
                } else {
                    submenu(menu, "menu-all")
                };
                for group in groups {
                    separator(&all);
                    let heading = MenuItem::with_label(&tr(group.title));
                    heading.set_sensitive(false);
                    all.append(&heading);
                    for (action, key) in group.items {
                        popup.item(&all, &choice_label(key), Command::Shelf(action), None);
                    }
                }
            }
            if kind == ShelfMenu::AllActions {
                return;
            }
            separator(menu);
            sort(&submenu(menu, "sort-by"));
            if state.nonempty {
                popup.item(menu, &tr("clear"), Command::Shelf(ShelfAction::Clear), None);
            }
            if dock {
                popup.item(menu, &tr("snap-edge"), Command::Dock, None);
            }
            let custom = submenu(menu, "menu-customize");
            popup.item(&custom, &tr("menu-rename"), Command::Rename, None);
            let colors = submenu(&custom, "color");
            for (i, key) in crate::settings::COLOR_NAMES.iter().enumerate() {
                popup.item(
                    &colors,
                    &tr(key),
                    Command::Color(i),
                    Some(state.settings.color == i),
                );
            }
            popup.item(
                &custom,
                &tr("pin"),
                Command::Pin,
                Some(state.settings.pinned),
            );
            if !super::indicator::connected(cx) {
                separator(menu);
                popup.item(
                    menu,
                    &tr("clipboard-shelf"),
                    Command::Shelf(ShelfAction::FromClipboard),
                    None,
                );
                if state.tour {
                    popup.item(menu, &tr("tour-replay"), Command::Tour, None);
                }
                popup.item(
                    menu,
                    &tr("upd-check"),
                    Command::Shelf(ShelfAction::Updates),
                    None,
                );
            }
            popup.item(menu, &tr("app-settings"), Command::Preferences, None);
        },
        run,
    )
}
