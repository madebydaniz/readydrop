use block2::StackBlock;
use gpui::{App, Context, Global, Window};
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, Message, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::{
    NSApplication, NSBezierPath, NSColor, NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSVariableStatusItemLength,
};
use objc2_foundation::{
    MainThreadMarker, NSData, NSObject, NSPoint, NSRect, NSSize, NSString, ns_string,
};

use crate::{Shelf, ShelfAction, ShelfWindow, Sort, open_shelf};

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn(usize)>]
    struct ReadyDropMenuTarget;

    impl ReadyDropMenuTarget {
        #[unsafe(method(readyDropSelect:))]
        fn select(&self, item: &NSMenuItem) {
            (self.ivars())(item.tag() as usize);
        }
    }
);

fn menu(
    mtm: MainThreadMarker,
    labels: impl IntoIterator<Item = &'static str>,
    on_select: impl Fn(usize) + 'static,
) -> (Retained<NSMenu>, Retained<ReadyDropMenuTarget>) {
    let target = menu_target(mtm, on_select);
    let menu = NSMenu::new(mtm);
    for (index, label) in labels.into_iter().enumerate() {
        let item = menu_item(&NSString::from_str(label), &target);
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

pub fn install(cx: &mut App) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../../assets/readydrop.png"));
    if let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) {
        // Cargo runs the executable without an app bundle to supply its Dock icon.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&icon)) };
    }
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        button.setImage(Some(&status_icon()));
        button.setToolTip(Some(ns_string!("ReadyDrop")));
    }
    let app = cx.to_async();
    let (menu, target) = menu(mtm, ["New Shelf", "Quit ReadyDrop"], move |index| {
        app.spawn(async move |cx| {
            cx.update(|cx| match index {
                0 => open_shelf(cx),
                1 => cx.quit(),
                _ => {}
            });
        })
        .detach();
    });
    status.setMenu(Some(&menu));
    cx.set_global(StatusMenu(menu));
    cx.on_app_quit(move |_| {
        let _keep_alive = &target;
        NSStatusBar::systemStatusBar().removeStatusItem(&status);
        async {}
    })
    .detach();
}

struct StatusMenu(Retained<NSMenu>);
impl Global for StatusMenu {}

pub struct Pin {
    menu: Retained<NSMenu>,
    item: Retained<NSMenuItem>,
    _target: Retained<ReadyDropMenuTarget>,
}

impl Drop for Pin {
    fn drop(&mut self) {
        self.menu.removeItem(&self.item);
    }
}

pub fn sync_pin(pin: &mut Option<Pin>, pinned: bool, title: &str, window: &Window, cx: &App) {
    if !pinned {
        *pin = None;
        return;
    }
    let Some(status) = cx.try_global::<StatusMenu>() else {
        return;
    };
    let title = NSString::from_str(title);
    if let Some(pin) = pin {
        pin.item.setTitle(&title);
        return;
    }
    let mtm = status.0.mtm();
    let app = window.to_async(cx);
    let select = move |_: usize| {
        app.spawn(async move |cx| {
            let _ = cx.update(|window, _| window.activate_window());
        })
        .detach();
    };
    let target = menu_target(mtm, select);
    let item = menu_item(&title, &target);
    status.0.insertItem_atIndex(&item, 1);
    *pin = Some(Pin {
        menu: status.0.clone(),
        item,
        _target: target,
    });
}

pub fn popup(
    shelf: &Shelf,
    expanded: bool,
    window: &Window,
    cx: &mut Context<ShelfWindow>,
) -> bool {
    let Some(view) = super::view(window) else {
        return false;
    };
    let view = view.retain();
    let app = window.to_async(cx);
    let this = cx.weak_entity();
    let choices = ShelfAction::menu(shelf.items.is_empty(), expanded);
    let labels: Vec<_> = choices.iter().map(|(_, label)| *label).collect();
    let (menu, target) = menu(view.mtm(), labels, move |index| {
        if let Some(&(action, _)) = choices.get(index) {
            let this = this.clone();
            app.spawn(async move |cx| {
                let _ = cx.update(|window, cx| {
                    let _ = this.update(cx, |shelf, cx| shelf.perform(action, window, cx));
                });
            })
            .detach();
        }
    });
    if expanded {
        if let Some((index, _)) = Sort::OPTIONS
            .iter()
            .enumerate()
            .find(|(_, (sort, _))| *sort == shelf.sort)
            && let Some(item) = menu.itemAtIndex(index as isize)
        {
            item.setState(1);
        }
        if objc2::available!(macos = 14.0) {
            let title = NSMenuItem::sectionHeaderWithTitle(ns_string!("Sort by"), view.mtm());
            menu.insertItem_atIndex(&title, 0);
        }
    }
    // NSMenu runs a nested event loop. Open it after the current GPUI update ends.
    cx.foreground_executor()
        .spawn(async move {
            let size = view.bounds().size;
            let top = if expanded { 52. } else { 38. };
            let y = if view.isFlipped() {
                top
            } else {
                size.height - top
            };
            let anchor = NSPoint::new(size.width - if expanded { 150. } else { 39. }, y);
            menu.popUpMenuPositioningItem_atLocation_inView(None, anchor, Some(&view));
            drop(target);
        })
        .detach();
    true
}
