use gpui::{App, Context, Window};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{NSImage, NSMenu, NSMenuItem, NSStatusBar, NSVariableStatusItemLength};
use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSString, ns_string};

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
    let target = ReadyDropMenuTarget::alloc(mtm).set_ivars(Box::new(on_select));
    // NSObject's init takes no arguments and preserves the subclass.
    let target: Retained<ReadyDropMenuTarget> = unsafe { msg_send![super(target), init] };
    let menu = NSMenu::new(mtm);
    for (index, label) in labels.into_iter().enumerate() {
        // AppKit sends the originating menu item to readyDropSelect:. Keep the
        // target alive alongside its menu because NSMenuItem doesn't retain it.
        let item = unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(label),
                Some(sel!(readyDropSelect:)),
                ns_string!(""),
            );
            item.setTarget(Some(&target));
            item
        };
        item.setTag(index as isize);
        menu.addItem(&item);
    }
    (menu, target)
}

pub fn install(cx: &App) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        let title = ns_string!("ReadyDrop");
        if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            ns_string!("tray.and.arrow.down"),
            Some(title),
        ) {
            button.setImage(Some(&icon));
        } else {
            button.setTitle(title);
        }
        button.setToolTip(Some(title));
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
    cx.on_app_quit(move |_| {
        let _keep_alive = &target;
        NSStatusBar::systemStatusBar().removeStatusItem(&status);
        async {}
    })
    .detach();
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
            let y = if view.isFlipped() {
                38.
            } else {
                size.height - 38.
            };
            let anchor = NSPoint::new(size.width - if expanded { 164. } else { 39. }, y);
            menu.popUpMenuPositioningItem_atLocation_inView(None, anchor, Some(&view));
            drop(target);
        })
        .detach();
    true
}
