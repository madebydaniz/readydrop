use crate::ui::components::picker::choice_label;
mod shelf;
pub(crate) use shelf::popup;

use block2::StackBlock;
use gpui::{App, Bounds, Context, Global, Pixels, Window};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSEventModifierFlags, NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSUserInterfaceLayoutDirection, NSVariableStatusItemLength, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSDate, NSDateFormatter, NSDateFormatterStyle, NSLocale, NSObject, NSPoint,
    NSRect, NSSize, NSString, ns_string,
};
use std::{cell::Cell, rc::Rc};

use crate::ShelfAction;
use crate::i18n::tr;

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn(usize)>]
    struct ReadyDropMenuTarget;

    impl ReadyDropMenuTarget {
        #[unsafe(method(readyDropColor:))]
        fn color(&self, button: &objc2_app_kit::NSButton) {
            (self.ivars())(button.tag() as usize);
        }

        #[unsafe(method(readyDropSelect:))]
        fn select(&self, item: &NSMenuItem) {
            (self.ivars())(item.tag() as usize);
        }
    }
);

fn tool_symbols(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "video-convert" => ("arrow.triangle.2.circlepath", "film"),
        "video-compress" => ("rectangle.compress.vertical", "film"),
        "video-fit" => ("scalemass", "film"),
        "video-crop" => ("crop", "film"),
        "video-resize" => ("arrow.up.left.and.arrow.down.right", "film"),
        "video-watermark" => ("textformat", "film"),
        "video-strip" => ("tag.slash", "tag"),
        "video-speed" => ("speedometer", "film"),
        "video-mute" => ("speaker.slash", "film"),
        "video-gif" => ("livephoto", "film"),
        "video-sdr" => ("sun.max", "film"),
        "flow-resize" => (
            "arrow.down.right.and.arrow.up.left",
            "arrow.up.left.and.arrow.down.right",
        ),
        "flow-convert" => ("arrow.2.squarepath", "arrow.triangle.2.circlepath"),
        "flow-compress" => ("rectangle.compress.vertical", "arrow.down.to.line"),
        "flow-strip" => ("tag.slash.fill", "tag"),
        "flow-images" => ("doc.badge.plus", "doc"),
        "flow-merge" => ("arrow.merge", "arrow.triangle.merge"),
        "flow-combine" => ("photo.on.rectangle.angled", "photo.on.rectangle"),
        "flow-extract" => ("text.viewfinder", "textformat.abc"),
        "flow-markdown" => ("doc.richtext", "doc.text"),
        "red-title" => ("lock.shield", "shield"),
        "flow-word" => ("doc.richtext", "doc.text"),
        "flow-searchable" => ("doc.text.magnifyingglass", "magnifyingglass"),
        "flow-optimize" => ("doc.badge.gearshape", "wand.and.stars"),
        _ => return None,
    })
}

fn menu_symbol(key: &str) -> Option<Retained<NSImage>> {
    if key == "new-shelf" {
        return Some(status_icon());
    }
    let bundle = match key {
        "reveal" => Some("com.apple.finder"),
        "menu-mail" => Some("com.apple.mail"),
        "menu-airdrop" => Some("com.apple.AirDrop"),
        _ => None,
    };
    if let Some(id) = bundle {
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        if let Some(path) = workspace
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))
            .and_then(|url| url.path())
        {
            let icon = workspace.iconForFile(&path);
            icon.setSize(NSSize::new(16., 16.));
            return Some(icon);
        }
    }
    if !objc2::available!(macos = 11.0) {
        return None;
    }
    let system_image = |name: &str| {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
    };
    if let Some((symbol, fallback)) = tool_symbols(key) {
        return system_image(symbol).or_else(|| system_image(fallback));
    }
    let symbol = match key {
        "flow-library" => "square.stack",
        "about" => "info.circle",
        "app-settings" => "gearshape",
        "upd-check" => "arrow.triangle.2.circlepath",
        "tour-replay" => "graduationcap",
        "quit" => "power",
        "pin" => "pin",
        "history" => "doc.on.doc",
        "all-shelves" => "rectangle.stack",
        "clear-history" => "trash",
        "review" => "square.grid.2x2",
        "reveal" => "folder",
        "quick-look" => "eye",
        "copy-paths" => "doc.on.doc",
        "paste" | "clipboard-shelf" => "doc.on.clipboard",
        "clear" => "delete.left",
        "menu-mail" => "envelope.fill",
        "menu-airdrop" => "airplayaudio",
        "menu-copy" => "doc.on.doc",
        "menu-copy-to" => "arrow.right.circle.fill",
        "menu-move-to" => "arrow.right.circle",
        "menu-all" => "ellipsis",
        "sort-by" => "arrow.up.arrow.down",
        "snap-edge" => "rectangle.lefthalf.inset.filled",
        "menu-customize" => "slider.horizontal.3",
        "menu-rename" | "menu-rename-files" => "pencil",
        "keep-space" => "rectangle.3.offgrid",
        "menu-text" => "doc.text",
        "menu-info" => "info.circle.fill",
        "menu-trash" => "trash",
        "arc-create" => "archivebox",
        "date-added" => "calendar",
        "name-az" => "arrow.up",
        "name-za" => "arrow.down",
        "kind" => "square.grid.3x3",
        "largest" => "chart.bar",
        _ => return None,
    };
    system_image(symbol)
}

fn set_menu_image(item: &NSMenuItem, image: Option<&NSImage>) {
    let Some(image) = image else { return };
    item.setImage(Some(image));
    if objc2::available!(macos = 27.0) {
        // AppKit 27 hides menu symbols by default. objc2-app-kit 0.3 lacks this NSInteger setter.
        const VISIBLE: isize = 1;
        unsafe {
            let _: () = msg_send![item, setPreferredImageVisibility: VISIBLE];
        }
    }
}

fn new_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.setUserInterfaceLayoutDirection(direction());
    menu
}

fn direction() -> NSUserInterfaceLayoutDirection {
    if crate::i18n::rtl() {
        NSUserInterfaceLayoutDirection::RightToLeft
    } else {
        NSUserInterfaceLayoutDirection::LeftToRight
    }
}

enum MenuKind {
    Actions,
    Settings,
}

impl MenuKind {
    fn image(&self, key: &str) -> Option<Retained<NSImage>> {
        match self {
            Self::Actions => menu_symbol(key),
            Self::Settings => None,
        }
    }
}

fn menu(
    mtm: MainThreadMarker,
    kind: MenuKind,
    labels: impl IntoIterator<Item = &'static str>,
    on_select: impl Fn(usize) + 'static,
) -> (Retained<NSMenu>, Retained<ReadyDropMenuTarget>) {
    let target = menu_target(mtm, on_select);
    let menu = new_menu(mtm);
    for (index, label) in labels.into_iter().enumerate() {
        let item = menu_item(&NSString::from_str(&choice_label(label)), &target);
        set_menu_image(&item, kind.image(label).as_deref());
        item.setTag(index as isize);
        menu.addItem(&item);
    }
    (menu, target)
}

fn menu_target(
    mtm: MainThreadMarker,
    select: impl Fn(usize) + 'static,
) -> Retained<ReadyDropMenuTarget> {
    let target = ReadyDropMenuTarget::alloc(mtm).set_ivars(Box::new(select));
    // NSObject's init takes no arguments and preserves the subclass.
    unsafe { msg_send![super(target), init] }
}

fn menu_item(title: &NSString, target: &ReadyDropMenuTarget) -> Retained<NSMenuItem> {
    // The menu owner retains the target because NSMenuItem only has a weak reference.
    unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(target.mtm()),
            title,
            Some(sel!(readyDropSelect:)),
            ns_string!(""),
        );
        item.setTarget(Some(target));
        item
    }
}

fn status_icon() -> Retained<NSImage> {
    let draw = StackBlock::new(|_: NSRect| {
        let rounded = |x, y, w, h, radius| {
            let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, radius, radius)
        };
        NSColor::blackColor().set();
        let outline = rounded(1.75, 1.75, 14.5, 14.5, 3.75);
        outline.setLineWidth(1.5);
        outline.stroke();
        rounded(5.5, 4.5, 7., 1.5, 0.75).fill();
        true.into()
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(18., 18.), false, &draw);
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(ns_string!("ReadyDrop")));
    image
}

use crate::onboarding::Entry;
const STATUS_ITEMS: [(&str, StatusAction); 7] = [
    ("new-shelf", StatusAction::New),
    ("clipboard-shelf", StatusAction::Paste),
    ("tour-replay", StatusAction::Onboarding(Entry::Quick)),
    ("about", StatusAction::About),
    ("app-settings", StatusAction::Preferences),
    ("upd-check", StatusAction::Updates),
    ("quit", StatusAction::Quit),
];

#[derive(Clone, Copy)]
pub(crate) enum StatusAction {
    New,
    Paste,
    About,
    Preferences,
    Updates,
    Onboarding(Entry),
    Quit,
    Clear,
    Reopen(usize),
}
pub(crate) fn install(cx: &mut App, dispatch: fn(StatusAction, &mut App)) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        button.setImage(Some(&status_icon()));
        button.setToolTip(Some(ns_string!("ReadyDrop")));
    }
    let app = cx.to_async();
    let labels = STATUS_ITEMS.map(|(key, _)| key);
    let (menu, target) = menu(mtm, MenuKind::Actions, labels, move |index| {
        let Some(&(_, action)) = STATUS_ITEMS.get(index) else {
            return;
        };
        app.spawn(async move |cx| {
            cx.update(|cx| dispatch(action, cx));
        })
        .detach();
    });
    let app = cx.to_async();
    let history_target = menu_target(mtm, move |index| {
        app.spawn(async move |cx| {
            let action = if index == 0 {
                StatusAction::Clear
            } else {
                StatusAction::Reopen(index - 1)
            };
            cx.update(|cx| dispatch(action, cx));
        })
        .detach();
    });
    let fixed_items: Vec<_> = menu.itemArray().iter().collect();
    for (item, (_, action)) in fixed_items.iter().zip(STATUS_ITEMS) {
        match action {
            StatusAction::Preferences => item.setKeyEquivalent(ns_string!(",")),
            StatusAction::Quit => item.setKeyEquivalent(ns_string!("q")),
            _ => {}
        }
    }
    menu.insertItem_atIndex(
        &NSMenuItem::separatorItem(mtm),
        (STATUS_ITEMS.len() - 1) as isize,
    );
    menu.insertItem_atIndex(&NSMenuItem::separatorItem(mtm), 2);
    status.setMenu(Some(&menu));
    cx.set_global(StatusMenu {
        menu,
        fixed_items,
        history_target,
        pin_target: Default::default(),
        recent_start: Cell::new(HISTORY_START),
    });
    cx.on_app_quit(move |_| {
        let _keep_alive = &target;
        NSStatusBar::systemStatusBar().removeStatusItem(&status);
        async {}
    })
    .detach();
}

struct StatusMenu {
    fixed_items: Vec<Retained<NSMenuItem>>,
    menu: Retained<NSMenu>,
    history_target: Retained<ReadyDropMenuTarget>,
    recent_start: Cell<usize>,
    pin_target: std::cell::RefCell<Option<Retained<ReadyDropMenuTarget>>>,
}
impl Global for StatusMenu {}

// New Shelf, clipboard and the fixed separator precede both history groups.
const HISTORY_START: usize = 3;

fn shelf_menu_label(title: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;

    let line = title.replace(['\n', '\r', '\u{2028}', '\u{2029}'], " ");
    let glyphs: Vec<_> = line.graphemes(true).collect();
    if glyphs.len() <= 28 {
        return line;
    }
    format!(
        "{}…{}",
        glyphs[..18].concat(),
        glyphs[glyphs.len() - 9..].concat()
    )
}

fn set_shelf_title(item: &NSMenuItem, title: &str) {
    let label = shelf_menu_label(title);
    item.setTitle(&NSString::from_str(&label));
    let full = (label != title).then(|| NSString::from_str(title));
    item.setToolTip(full.as_deref());
}

fn history_dates(language: &str) -> Retained<NSDateFormatter> {
    let dates = NSDateFormatter::new();
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str(language));
    dates.setLocale(Some(&locale));
    dates.setDateStyle(NSDateFormatterStyle::ShortStyle);
    dates.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    dates.setDoesRelativeDateFormatting(true);
    dates
}

pub(crate) fn refresh_language(cx: &mut App) {
    if let Some(status) = cx.try_global::<StatusMenu>() {
        status.menu.setUserInterfaceLayoutDirection(direction());
        for (item, (key, _)) in status.fixed_items.iter().zip(STATUS_ITEMS) {
            item.setTitle(&NSString::from_str(&tr(key)));
        }
    }
}

pub fn refresh_shortcuts(cx: &App) {
    let Some(status) = cx.try_global::<StatusMenu>() else {
        return;
    };
    let menu = &status.menu;
    let start = status.recent_start.get();
    let bindings = cx
        .global::<crate::settings::activation::Activation>()
        .shortcuts
        .0;
    for (index, binding) in bindings.iter().take(2).enumerate() {
        let item = menu.itemAtIndex(index as isize).unwrap();
        if binding.enabled {
            binding.menu_key(&item);
        } else {
            item.setKeyEquivalent(&NSString::from_str(status_key(index, start)));
            item.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        }
    }
    for item in menu
        .itemArray()
        .iter()
        .skip(start)
        .take_while(|item| !item.isSeparatorItem())
    {
        let first = if let Some(all) = item.submenu() {
            all.itemAtIndex(0)
        } else if item.tag() == 1 {
            Some(item)
        } else {
            None
        };
        if let Some(first) = first {
            if bindings[2].enabled {
                bindings[2].menu_key(&first);
            } else {
                first.setKeyEquivalent(ns_string!(""));
            }
        }
    }
}

pub(crate) fn refresh_history<'a>(
    cx: &App,
    entries: impl Iterator<Item = (&'a str, u64)>,
    recent: usize,
    pins: Vec<&crate::history::SavedShelf>,
    select: fn(uuid::Uuid, &mut App),
) {
    let Some(status) = cx.try_global::<StatusMenu>() else {
        return;
    };
    let menu = &status.menu;
    let mtm = menu.mtm();
    let start = HISTORY_START as isize;
    let after_history = &status.fixed_items[2];
    for _ in start..menu.indexOfItem(after_history) {
        menu.removeItemAtIndex(start);
    }
    let insert = |item: &NSMenuItem| menu.insertItem_atIndex(item, menu.indexOfItem(after_history));
    let dates = history_dates(crate::i18n::locale());
    let history_date =
        |seconds: u64| dates.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds as f64));
    status.pin_target.take();
    if !pins.is_empty() {
        let shortcut_count = pins.len() + 3;
        let ids: Vec<_> = pins.iter().map(|p| p.id).collect();
        let app = cx.to_async();
        let target = menu_target(mtm, move |index| {
            let Some(&id) = ids.get(index) else { return };
            app.spawn(async move |cx| cx.update(|cx| select(id, cx)))
                .detach();
        });
        let title = NSString::from_str(&tr("pinned-shelves"));
        let header = if objc2::available!(macos = 14.0) {
            NSMenuItem::sectionHeaderWithTitle(&title, mtm)
        } else {
            let item = NSMenuItem::new(mtm);
            item.setTitle(&title);
            item
        };
        insert(&header);
        for (index, pin) in pins.into_iter().enumerate() {
            let item = menu_item(ns_string!(""), &target);
            item.setTag(index as isize);
            set_menu_image(&item, menu_symbol("pin").as_deref());
            let state = pin.pin_subtitle(|seconds| history_date(seconds).to_string());
            if objc2::available!(macos = 14.0) {
                set_shelf_title(&item, &pin.title);
                item.setSubtitle(Some(&NSString::from_str(&state)));
            } else {
                item.setTitle(&NSString::from_str(&format!(
                    "{} · {state}",
                    shelf_menu_label(&pin.title)
                )));
            }
            item.setKeyEquivalent(&NSString::from_str(status_key(index + 2, shortcut_count)));
            item.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
            insert(&item);
        }
        status.pin_target.replace(Some(target));
        insert(&NSMenuItem::separatorItem(mtm));
    }
    status
        .recent_start
        .set(menu.indexOfItem(after_history) as usize);
    let bindings = cx
        .global::<crate::settings::activation::Activation>()
        .shortcuts
        .0;
    let mut entries = entries.peekable();
    if entries.peek().is_none() {
        return;
    }
    if objc2::available!(macos = 14.0) {
        insert(&NSMenuItem::sectionHeaderWithTitle(
            &NSString::from_str(&tr("recent-shelves")),
            mtm,
        ));
    }

    let all = new_menu(mtm);
    let icon = menu_symbol("history");
    for (index, (title, closed_at)) in entries.enumerate() {
        let subtitle = history_date(closed_at);
        let row = || {
            let item = menu_item(ns_string!(""), &status.history_target);
            set_shelf_title(&item, title);
            item.setTag(index as isize + 1);
            if index == 0 && bindings[2].enabled {
                bindings[2].menu_key(&item);
            }
            set_menu_image(&item, icon.as_deref());
            if objc2::available!(macos = 14.0) {
                item.setSubtitle(Some(&subtitle));
            } else {
                item.setToolTip(Some(&subtitle));
            }
            item
        };
        if index < recent {
            insert(&row());
        }
        all.addItem(&row());
    }

    all.addItem(&NSMenuItem::separatorItem(mtm));
    let clear = menu_item(
        &NSString::from_str(&tr("clear-history")),
        &status.history_target,
    );
    set_menu_image(&clear, menu_symbol("clear-history").as_deref());
    clear.setTag(0);
    all.addItem(&clear);
    let more = NSMenuItem::new(mtm);
    more.setTitle(&NSString::from_str(&tr("all-shelves")));
    set_menu_image(&more, menu_symbol("all-shelves").as_deref());
    more.setSubmenu(Some(&all));
    insert(&more);
    insert(&NSMenuItem::separatorItem(mtm));
}

fn status_key(index: usize, count: usize) -> &'static str {
    match index {
        0 => "n",
        i if i + 1 == count => "q",
        2..=10 => ["1", "2", "3", "4", "5", "6", "7", "8", "9"][index - 2],
        _ => "",
    }
}

pub fn dispatch_shortcut(key: &str, cx: &App) -> bool {
    let Some(status) = cx.try_global::<StatusMenu>() else {
        return false;
    };
    if key == "n" {
        status.menu.performActionForItemAtIndex(0);
        return true;
    }
    if !key.is_empty()
        && let Some(i) = status.menu.itemArray().iter().position(|item| {
            item.isEnabled()
                && item.keyEquivalentModifierMask() == NSEventModifierFlags::Command
                && item.keyEquivalent().to_string() == key
        })
    {
        status.menu.performActionForItemAtIndex(i as isize);
        return true;
    }
    false
}

pub(crate) fn choose_value<T: Copy + PartialEq + 'static>(
    choices: &'static [(T, &'static str)],
    selected: Option<T>,
    apply: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
    anchor: gpui::Point<Pixels>,
    window: &Window,
    cx: &App,
) -> Option<Dismissal> {
    let view = super::view(window)?.retain();
    let app = window.to_async(cx);
    let labels = choices.iter().map(|(_, key)| *key);
    let (menu, target) = menu(view.mtm(), MenuKind::Settings, labels, move |index| {
        let value = choices[index].0;
        let apply = apply.clone();
        app.spawn(async move |cx| {
            let _ = cx.update(|window, cx| {
                apply(value, window, cx);
                window.refresh();
            });
        })
        .detach();
    });
    let current = choices
        .iter()
        .position(|(value, _)| Some(*value) == selected)
        .and_then(|i| menu.itemAtIndex(i as isize));
    if let Some(item) = &current {
        item.setState(1);
    }
    Some(show_popup(view, menu, target, anchor, current, cx))
}

pub(crate) struct Dismissal(Rc<Cell<f64>>);

fn event_time() -> f64 {
    MainThreadMarker::new()
        .and_then(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).currentEvent())
        .map_or(0., |event| event.timestamp())
}

impl Dismissal {
    // AppKit can forward the dismissing key or click after menu tracking has returned.
    pub(crate) fn consumed(self) -> bool {
        let time = event_time();
        time > 0. && time <= self.0.get()
    }
}

fn show_popup(
    view: Retained<NSView>,
    menu: Retained<NSMenu>,
    target: Retained<ReadyDropMenuTarget>,
    anchor: gpui::Point<Pixels>,
    current: Option<Retained<NSMenuItem>>,
    cx: &App,
) -> Dismissal {
    let closed = Rc::new(Cell::new(0.));
    let dismissal = Dismissal(closed.clone());
    // NSMenu runs a nested event loop. Open it after the current GPUI update ends.
    cx.foreground_executor()
        .spawn(async move {
            let x = f64::from(anchor.x) - menu.size().width / 2.;
            let top = f64::from(anchor.y);
            let y = if view.isFlipped() {
                top
            } else {
                view.bounds().size.height - top
            };
            menu.popUpMenuPositioningItem_atLocation_inView(
                current.as_deref(),
                NSPoint::new(x, y),
                Some(&view),
            );
            closed.set(event_time());
            drop(target);
        })
        .detach();
    dismissal
}

#[cfg(test)]
mod tests {
    use super::{NSDate, history_dates, status_key};

    #[test]
    fn shelf_menu_labels_are_compact_and_keep_graphemes_intact() {
        use super::shelf_menu_label;
        let accent = "e\u{301}";
        let exact = accent.repeat(28);
        assert_eq!(shelf_menu_label(&exact), exact);
        let long = format!("{exact}ReadyDrop");
        assert_eq!(
            shelf_menu_label(&long),
            format!("{}…ReadyDrop", accent.repeat(18))
        );
        assert_eq!(shelf_menu_label("Atlas\nLogs"), "Atlas Logs");
    }

    #[test]
    fn settings_choices_are_plain_text_even_when_actions_have_icons() {
        use super::MenuKind;
        assert!(MenuKind::Actions.image("new-shelf").is_some());
        for key in [
            "new-shelf",
            "clipboard-shelf",
            "shift",
            "command",
            "control",
        ] {
            assert!(MenuKind::Settings.image(key).is_none());
        }
        for key in ["Shift", "Command", "Control"] {
            assert_eq!(super::choice_label(&key.to_lowercase()), key);
        }
    }

    #[test]
    fn native_media_tools_have_distinct_symbols() {
        let mut names = std::collections::HashSet::new();
        for tool in crate::flow::Tool::GROUPS.into_iter().flatten() {
            let key = tool.label();
            let (symbol, fallback) = super::tool_symbols(key).unwrap();
            assert!(names.insert(symbol) && names.insert(fallback), "{key}");
            if objc2::available!(macos = 11.0) {
                assert!(super::menu_symbol(key).is_some(), "{key}");
            }
        }
    }

    #[test]
    fn quick_start_is_the_only_tour_in_the_status_menu() {
        let routes: Vec<_> = super::STATUS_ITEMS
            .iter()
            .filter_map(|(label, action)| match action {
                super::StatusAction::Onboarding(entry) => Some((*label, *entry)),
                _ => None,
            })
            .collect();
        assert_eq!(routes, [("tour-replay", super::Entry::Quick)]);
    }

    #[test]
    fn native_menu_actions_have_symbols() {
        if objc2::available!(macos = 11.0) {
            let actions = crate::shelf::window::menu::file_menu()
                .into_iter()
                .chain(super::ShelfAction::sort_options())
                .map(|(_, key)| key);
            for key in actions.chain([
                "new-shelf",
                "clipboard-shelf",
                "about",
                "app-settings",
                "tour-replay",
                "quit",
                "pin",
                "history",
                "all-shelves",
                "clear-history",
                "menu-mail",
                "menu-airdrop",
                "menu-copy",
                "menu-copy-to",
                "menu-move-to",
                "menu-all",
                "flow-library",
                "red-title",
                "menu-customize",
                "menu-rename",
                "menu-rename-files",
                "menu-info",
                "menu-text",
                "menu-trash",
                "sort-by",
                "snap-edge",
                "keep-space",
            ]) {
                assert!(super::menu_symbol(key).is_some(), "{key}");
            }
        }
    }

    #[test]
    fn history_uses_the_app_language_for_relative_dates() {
        let dates = history_dates("fa");
        let today = NSDate::date();
        assert!(dates.stringFromDate(&today).to_string().contains("امروز"));

        assert!(
            history_dates("de")
                .stringFromDate(&today)
                .to_string()
                .contains("Heute")
        );
    }

    #[test]
    fn status_keys_keep_pin_numbers_independent_of_clipboard() {
        let keys = |size| (0..size).map(|i| status_key(i, size)).collect::<Vec<_>>();
        assert_eq!(keys(3), ["n", "", "q"]);
        assert_eq!(keys(4), ["n", "", "1", "q"]);
        assert_eq!(
            keys(13),
            [
                "n", "", "1", "2", "3", "4", "5", "6", "7", "8", "9", "", "q"
            ]
        );
    }
}
