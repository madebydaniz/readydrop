use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{Bounds, Context, Div, Pixels, Task, div, prelude::*, px};
use objc2::{MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSFont, NSPopover, NSPopoverBehavior, NSTextAlignment, NSTextField, NSView, NSViewController,
};
use objc2_foundation::{NSPoint, NSRect, NSRectEdge, NSSize, NSString};

use super::{Preferences, row, target};
use crate::{
    i18n::{rtl, tr},
    icon, macos,
};

pub(super) struct Hint {
    key: &'static str,
    _hover: Task<()>,
}

struct Bubble(Retained<NSPopover>);

impl Drop for Bubble {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn show(key: &str, bounds: Bounds<Pixels>, anchor: &NSView) -> Bubble {
    let mtm = anchor.mtm();
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(&tr(key)), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(13.)));
    label.setAlignment(if rtl() {
        NSTextAlignment::Right
    } else {
        NSTextAlignment::Left
    });
    label.setPreferredMaxLayoutWidth(246.);
    label.setMaximumNumberOfLines(0);
    let measured = label.sizeThatFits(NSSize::new(246., 1000.));
    let size = NSSize::new(246., measured.height.ceil());
    label.setFrame(NSRect::new(NSPoint::new(14., 12.), size));
    let content = NSSize::new(size.width + 28., size.height + 24.);
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0., 0.), content),
    );
    view.addSubview(&label);
    let controller = NSViewController::new(mtm);
    controller.setView(&view);
    let popup = NSPopover::new(mtm);
    popup.setBehavior(NSPopoverBehavior::ApplicationDefined);
    popup.setAnimates(false);
    popup.setContentViewController(Some(&controller));
    popup.setContentSize(content);
    let (y, edge) = if anchor.isFlipped() {
        (f64::from(bounds.origin.y), NSRectEdge::MinY)
    } else {
        (
            anchor.bounds().size.height - f64::from(bounds.bottom()),
            NSRectEdge::MaxY,
        )
    };
    let rect = NSRect::new(
        NSPoint::new(bounds.origin.x.into(), y),
        NSSize::new(bounds.size.width.into(), bounds.size.height.into()),
    );
    popup.showRelativeToRect_ofView_preferredEdge(rect, anchor, edge);
    if let Some(window) = view.window() {
        window.setIgnoresMouseEvents(true);
    }
    Bubble(popup)
}

pub(super) fn info(control: impl IntoElement, key: &'static str, cx: &Context<Preferences>) -> Div {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let anchor = bounds.clone();
    let button = target(key)
        .debug_selector(|| key.to_owned())
        .aria_label(tr(key))
        .size(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icon(
            "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M12 7v1m-2 3h2v6m-2 0h4",
            14.,
            0x87878b,
        ))
        .on_hover(cx.listener(move |this, over: &bool, window, cx| {
            if !over {
                if this.hint.as_ref().is_some_and(|h| h.key == key) {
                    this.hint = None;
                }
                return;
            }
            let Some(view) = macos::view(window).map(objc2::Message::retain) else {
                return;
            };
            let delay = cx.background_executor().timer(Duration::from_millis(150));
            let bounds = bounds.clone();
            let task = cx.foreground_executor().spawn(async move {
                delay.await;
                if view.window().is_some_and(|w| w.isVisible()) {
                    // Canceling the hover task also dismisses the popover.
                    let _bubble = show(key, bounds.get(), &view);
                    std::future::pending::<()>().await;
                }
            });
            this.hint = Some(Hint { key, _hover: task });
        }));
    row().gap(px(4.)).child(control).child(
        div()
            .flex_none()
            .on_children_prepainted(move |children, _, _| anchor.set(children[0]))
            .child(button),
    )
}
