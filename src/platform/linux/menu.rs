use crate::{
    i18n::{self, tr},
    shelf::window::{
        ShelfAction, ShelfMenu,
        menu::{Command, MenuState},
    },
    ui::components::picker::choice_label,
};
use gpui::{App, Pixels, Point, Window};
use gtk::{
    Menu, MenuItem,
    gdk_pixbuf::{PixbufLoader, prelude::PixbufLoaderExt},
    prelude::*,
};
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

fn decorate(item: &MenuItem, path: &str) {
    // Use the same artwork as the shared GPUI buttons, tinted for the GTK theme.
    let Ok(loader) = PixbufLoader::with_type("svg") else {
        return;
    };
    let Some(label) = item.child() else { return };
    let color = item.style_context().color(gtk::StateFlags::NORMAL);
    let stroke = format!(
        "rgb({},{},{})",
        (255. * color.red()) as u8,
        (255. * color.green()) as u8,
        (255. * color.blue()) as u8
    );
    loader.set_size(16, 16);
    let written = loader.write(crate::ui::icon_svg(path, &stroke).as_bytes());
    if loader.close().is_err() || written.is_err() {
        return;
    }
    let Some(icon) = loader.pixbuf() else { return };
    if let Some(accessible) = item.accessible() {
        use gtk::atk::prelude::AtkObjectExt;
        accessible.set_accessible_name(item.label().as_deref());
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.pack_start(&gtk::Image::from_pixbuf(Some(&icon)), false, false, 0);
    item.remove(&label);
    row.pack_start(&label, true, true, 0);
    item.add(&row);
}

impl Popup<Command> {
    fn command(&self, parent: &Menu, label: &str, command: Command) {
        let item = self.item(parent, label, command, None);
        let path = match command {
            Command::Shelf(action) => action.icon_path(),
            Command::Preferences => ShelfAction::AppSettings.icon_path(),
            Command::Rename => ShelfAction::RenameFiles.icon_path(),
            Command::Dock => crate::ui::STACK,
            Command::Tour => crate::ui::INFO,
            _ => return,
        };
        decorate(&item, path);
    }
}

fn submenu(parent: &Menu, key: &str) -> Menu {
    let item = MenuItem::with_label(&tr(key));
    let child = Menu::new();
    item.set_submenu(Some(&child));
    parent.append(&item);
    let path = match key {
        "menu-all" => crate::ui::GRID,
        "menu-customize" => crate::ui::SLIDERS,
        "sort-by" => "M7 3v18l-4-4m14 4V3l4 4",
        _ => return child,
    };
    decorate(&item, path);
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
    keyboard_anchor: Option<Point<Pixels>>,
    build: impl FnOnce(&Popup<T>, &Menu),
    apply: impl FnOnce(T, &mut Window, &mut App) + 'static,
) -> bool {
    if cx.is_test() || super::init_desktop().is_err() {
        return false;
    }
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(crate::ui::theme::dark(window));
    }
    gtk::Widget::set_default_direction(if i18n::rtl() {
        gtk::TextDirection::Rtl
    } else {
        gtk::TextDirection::Ltr
    });
    let menu = Menu::new();
    let popup = Popup(Rc::new(Cell::new(None)));
    build(&popup, &menu);
    menu.show_all();
    // A keyboard invocation has no pointer position associated with the control.
    if let Some(position) = keyboard_anchor
        && crate::platform::x11_drag(cx)
        && let Some(root) = gtk::gdk::Screen::default().and_then(|s| s.root_window())
        && let Some(keyboard) = root
            .display()
            .default_seat()
            .and_then(|seat| seat.keyboard())
    {
        use gtk::gdk::{Event, EventType, Gravity, Rectangle};
        let origin = window.bounds().origin + position;
        let scale = window.scale_factor() / root.scale_factor() as f32;
        let coord = |v: Pixels| (v.as_f32() * scale).round() as i32;
        let rect = Rectangle::new(coord(origin.x), coord(origin.y), 1, 1);
        // GPUI receives the key directly. Give GTK the originating device for the grab.
        let mut trigger = Event::new(EventType::KeyPress);
        trigger.set_device(Some(&keyboard));
        menu.popup_at_rect(
            &root,
            &rect,
            Gravity::SouthWest,
            Gravity::NorthWest,
            Some(&trigger),
        );
    } else {
        menu.popup_easy(0, gtk::current_event_time());
    }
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
    event: &gpui::ClickEvent,
    apply: impl FnOnce(T, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> bool {
    show(
        window,
        cx,
        matches!(event, gpui::ClickEvent::Keyboard(_)).then(|| event.position()),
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
        None,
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
                    popup.command(
                        menu,
                        &tr(crate::platform::REVEAL_LABEL),
                        Command::Shelf(ShelfAction::Reveal),
                    );
                    separator(menu);
                }
                popup.command(menu, &tr("paste"), Command::Shelf(ShelfAction::Paste));
                if state.count > 0 {
                    popup.command(menu, &state.copy_label, Command::Shelf(ShelfAction::Copy));
                    if state.can_transfer {
                        for (action, key) in ShelfAction::TRANSFERS {
                            popup.command(menu, &tr(key), Command::Shelf(action));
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
                        popup.command(&all, &choice_label(key), Command::Shelf(action));
                    }
                }
            }
            if kind == ShelfMenu::AllActions {
                return;
            }
            separator(menu);
            sort(&submenu(menu, "sort-by"));
            if state.nonempty {
                popup.command(menu, &tr("clear"), Command::Shelf(ShelfAction::Clear));
            }
            if dock {
                popup.command(menu, &tr("snap-edge"), Command::Dock);
            }
            let custom = submenu(menu, "menu-customize");
            popup.command(&custom, &tr("menu-rename"), Command::Rename);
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
                popup.command(
                    menu,
                    &tr("clipboard-shelf"),
                    Command::Shelf(ShelfAction::FromClipboard),
                );
                if state.tour {
                    popup.command(menu, &tr("tour-replay"), Command::Tour);
                }
                popup.command(menu, &tr("upd-check"), Command::Shelf(ShelfAction::Updates));
            }
            popup.command(menu, &tr("app-settings"), Command::Preferences);
        },
        run,
    )
}
