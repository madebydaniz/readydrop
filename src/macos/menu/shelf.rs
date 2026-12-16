use std::{cell::RefCell, rc::Rc};

use gpui::{point, px};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSArray, NSURL};

use super::*;
use crate::{
    Sort,
    i18n::counted,
    macos::{
        interaction::{self, Interaction},
        preferences, settings,
    },
};

#[derive(Clone, Copy)]
enum Command {
    Shelf(ShelfAction),
    Copy,
    Dock,
    Rename,
    Color(usize),
    Pin,
    Space,
    Preferences,
}

impl Command {
    fn run(
        self,
        shelf: &mut ShelfWindow,
        button: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        match self {
            Self::Shelf(action) => shelf.perform(action, window, cx),
            Self::Copy => {
                let urls: Vec<_> = shelf
                    .available_paths()
                    .iter()
                    .filter_map(NSURL::from_file_path)
                    .collect();
                if !urls.is_empty() {
                    let objects = urls
                        .iter()
                        .map(|url| ProtocolObject::from_ref(&**url))
                        .collect::<Vec<_>>();
                    let board = NSPasteboard::generalPasteboard();
                    board.clearContents();
                    board.writeObjects(&NSArray::from_slice(&objects));
                }
            }
            Self::Dock => interaction::move_to(
                window,
                cx,
                interaction::BorderClick::Edge,
                &mut shelf.transition,
            ),
            Self::Rename => shelf.show_settings(button, window, cx),
            Self::Preferences => cx.defer(preferences::open),
            Self::Color(_) | Self::Pin | Self::Space => {
                let mut options = shelf.settings.clone();
                match self {
                    Self::Color(index) => options.color = index,
                    Self::Pin => options.pinned = !options.pinned,
                    Self::Space => options.own_space = !options.own_space,
                    _ => unreachable!(),
                }
                shelf.apply_settings(options, window, cx);
            }
        }
    }
}

struct Builder {
    target: Retained<ReadyDropMenuTarget>,
    commands: Rc<RefCell<Vec<Command>>>,
}

impl Builder {
    fn register(&self, command: Command) -> isize {
        let mut commands = self.commands.borrow_mut();
        let tag = commands.len() as isize;
        commands.push(command);
        tag
    }

    fn item(&self, menu: &NSMenu, key: &str, command: Option<Command>) -> Retained<NSMenuItem> {
        let item = if let Some(command) = command {
            let item = menu_item(&NSString::from_str(&choice_label(key)), &self.target);
            item.setTag(self.register(command));
            item
        } else {
            let item = NSMenuItem::new(menu.mtm());
            item.setTitle(&NSString::from_str(&tr(key)));
            item.setEnabled(false);
            item
        };
        set_menu_image(&item, menu_symbol(key).as_deref());
        menu.addItem(&item);
        item
    }

    fn submenu(&self, menu: &NSMenu, key: &str) -> Retained<NSMenu> {
        let child = new_menu(menu.mtm());
        let item = self.item(menu, key, None);
        item.setSubmenu(Some(&child));
        item.setEnabled(true);
        child
    }

    fn heading(&self, menu: &NSMenu, key: &str) {
        if objc2::available!(macos = 14.0) {
            menu.addItem(&NSMenuItem::sectionHeaderWithTitle(
                &NSString::from_str(&tr(key)),
                menu.mtm(),
            ));
        } else {
            self.item(menu, key, None);
        }
    }

    fn customize(&self, menu: &NSMenu, shelf: &ShelfWindow) {
        let custom = self.submenu(menu, "menu-customize");
        self.item(&custom, "menu-rename", Some(Command::Rename));
        separator(&custom);
        self.heading(&custom, "color");
        let palette = NSView::initWithFrame(
            NSView::alloc(menu.mtm()),
            NSRect::new(NSPoint::default(), NSSize::new(184., 62.)),
        );
        for (index, color) in crate::settings::COLORS.into_iter().enumerate() {
            let origin = NSPoint::new(
                22. + (index % 5) as f64 * 32.,
                36. - (index / 5) as f64 * 29.,
            );
            let button = settings::swatch(
                &palette,
                index,
                color,
                NSRect::new(origin, NSSize::new(21., 21.)),
            );
            if shelf.settings.color == index
                && let Some(layer) = button.layer()
            {
                layer.setBorderWidth(2.);
            }
            button.setTag(self.register(Command::Color(index)));
            // The popup retains the target through tracking, including the custom view.
            unsafe {
                button.setTarget(Some(&self.target));
                button.setAction(Some(sel!(readyDropColor:)));
            }
        }
        let item = NSMenuItem::new(menu.mtm());
        item.setView(Some(&palette));
        custom.addItem(&item);
        separator(&custom);
        self.item(&custom, "pin", Some(Command::Pin))
            .setState(shelf.settings.pinned.into());
        self.item(&custom, "keep-space", Some(Command::Space))
            .setState(shelf.settings.own_space.into());
    }

    fn populate(&self, menu: &NSMenu, shelf: &ShelfWindow, prefs: &Interaction) {
        let count = shelf.shelf.items.iter().filter(|i| i.available()).count();
        let available = count > 0;
        let can_transfer = shelf.can_transfer();
        let mut nested = Vec::new();
        let mut place = |action, key| {
            if prefs.in_submenu(key) {
                nested.push((action, key));
            } else {
                self.item(menu, key, Some(Command::Shelf(action)));
            }
        };
        if available {
            place(ShelfAction::Reveal, "reveal");
            place(ShelfAction::Preview, "quick-look");
            separator(menu);
            self.item(menu, "menu-airdrop", None);
            self.item(menu, "menu-mail", None);
            separator(menu);
        }
        place(ShelfAction::Paste, "paste");
        if available {
            self.item(menu, "menu-copy", Some(Command::Copy))
                .setTitle(&NSString::from_str(&counted(
                    if count == 1 {
                        "menu-copy-one"
                    } else {
                        "menu-copy"
                    },
                    count,
                )));
            if can_transfer {
                for (action, key) in ShelfAction::TRANSFERS {
                    place(action, key);
                }
            }
            place(ShelfAction::GetInfo, "menu-info");
            if can_transfer {
                place(ShelfAction::RenameFiles, "menu-rename-files");
            }
            if !shelf.expanded {
                place(ShelfAction::Review, "review");
            }
            place(ShelfAction::Archive, "arc-create");
            place(ShelfAction::CopyPaths, "copy-paths");
        }
        place(ShelfAction::ArchiveSettings, "arc-shelf");
        if can_transfer {
            place(ShelfAction::Trash, "menu-trash");
        }
        let nonempty = !shelf.shelf.items.is_empty();
        if nonempty && prefs.in_submenu("clear") {
            nested.push((ShelfAction::Clear, "clear"));
        }
        let copy_text = Some(Command::Shelf(ShelfAction::CopyText));
        let has_files = shelf.shelf.available_files().next().is_some();
        let nested_text = has_files && prefs.in_submenu("menu-text");
        if has_files && !nested_text {
            self.item(menu, "menu-text", copy_text);
        }
        if nested_text || !nested.is_empty() {
            let all = self.submenu(menu, "menu-all");
            if nested_text {
                self.heading(&all, "menu-text-actions");
                self.item(&all, "menu-text", copy_text);
            }
            if !nested.is_empty() && available {
                if nested_text {
                    separator(&all);
                }
                self.heading(&all, "menu-general");
            }
            for (action, key) in nested {
                self.item(&all, key, Some(Command::Shelf(action)));
            }
        }
        separator(menu);
        let sort = self.submenu(menu, "sort-by");
        for (value, label) in Sort::OPTIONS {
            self.item(&sort, label, Some(Command::Shelf(ShelfAction::Sort(value))))
                .setState((value == shelf.shelf.sort).into());
        }
        if nonempty && !prefs.in_submenu("clear") {
            self.item(menu, "clear", Some(Command::Shelf(ShelfAction::Clear)));
        }
        self.item(menu, "snap-edge", Some(Command::Dock));
        self.customize(menu, shelf);
        self.item(menu, "app-settings", Some(Command::Preferences));
    }
}

fn separator(menu: &NSMenu) {
    if menu.numberOfItems() > 0 {
        menu.addItem(&NSMenuItem::separatorItem(menu.mtm()));
    }
}

pub fn popup(
    shelf: &ShelfWindow,
    button: Bounds<Pixels>,
    window: &Window,
    cx: &mut Context<ShelfWindow>,
) -> bool {
    let Some(view) = crate::macos::view(window) else {
        return false;
    };
    let menu = new_menu(view.mtm());
    let root = menu.clone();
    let app = window.to_async(cx);
    let this = cx.weak_entity();
    let commands = Rc::new(RefCell::new(Vec::new()));
    let actions = commands.clone();
    let target = menu_target(view.mtm(), move |index| {
        let Some(command) = actions.borrow().get(index).copied() else {
            return;
        };
        if matches!(command, Command::Color(_)) {
            root.cancelTracking();
        }
        let this = this.clone();
        app.spawn(async move |cx| {
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |shelf, cx| command.run(shelf, button, window, cx));
            });
        })
        .detach();
    });
    let builder = Builder { target, commands };
    builder.populate(
        &menu,
        shelf,
        Interaction::get(cx).unwrap_or(&Interaction::default()),
    );
    let anchor = point(
        button.center().x + px(menu.size().width as f32 / 2. - 16.),
        button.bottom() - px(4.),
    );
    show_popup(view.retain(), menu, builder.target, anchor, None, cx);
    true
}
