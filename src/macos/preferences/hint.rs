use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{Bounds, Context, Div, Pixels, Task, div, prelude::*, px};
use objc2::{MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSFont, NSPopover, NSPopoverBehavior, NSTextAlignment, NSTextField, NSView, NSViewController,
};
use objc2_foundation::{NSPoint, NSRect, NSRectEdge, NSSize, NSString};

use super::{Preferences, row};
use crate::{
    i18n::{rtl, tr},
    macos,
};

mod comparison;

pub(crate) struct Hint {
    over: Option<Rc<Cell<bool>>>,
    key: &'static str,
    _hover: Task<()>,
}

struct Bubble(Retained<NSPopover>);

impl Drop for Bubble {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn text(key: &str, anchor: &NSView) -> Retained<NSView> {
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
    view
}

fn show(view: &NSView, bounds: Bounds<Pixels>, anchor: &NSView, interactive: bool) -> Bubble {
    let mtm = anchor.mtm();
    let controller = NSViewController::new(mtm);
    controller.setView(view);
    let popup = NSPopover::new(mtm);
    popup.setBehavior(NSPopoverBehavior::ApplicationDefined);
    popup.setAnimates(false);
    popup.setContentViewController(Some(&controller));
    popup.setContentSize(view.frame().size);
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
        window.setIgnoresMouseEvents(!interactive);
    }
    Bubble(popup)
}

pub(super) fn info(control: impl IntoElement, key: &'static str, cx: &Context<Preferences>) -> Div {
    row()
        .gap(px(4.))
        .child(control)
        .child(button(key, |p| &mut p.hint, |_| None, cx))
}

pub(crate) fn button<V: 'static>(
    key: &'static str,
    slot: fn(&mut V) -> &mut Option<Hint>,
    rows: impl Fn(&V) -> Option<Vec<[String; 2]>> + 'static,
    cx: &Context<V>,
) -> Div {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let anchor = bounds.clone();
    let button =
        crate::info_button(key).on_hover(cx.listener(move |this, over: &bool, window, cx| {
            if !over {
                let current = slot(this);
                if let Some(hint) = current.as_ref().filter(|h| h.key == key) {
                    if let Some(over) = &hint.over {
                        over.set(false);
                    } else {
                        *current = None;
                    }
                }
                return;
            }
            let Some(view) = macos::view(window).map(objc2::Message::retain) else {
                return;
            };
            let rows = rows(this);
            let over = rows.as_ref().map(|_| Rc::new(Cell::new(true)));
            let hovered = over.clone();
            let executor = cx.background_executor().clone();
            let bounds = bounds.clone();
            let task = cx.foreground_executor().spawn(async move {
                executor.timer(Duration::from_millis(150)).await;
                if !view.window().is_some_and(|w| w.isVisible())
                    || hovered.as_ref().is_some_and(|h| !h.get())
                {
                    return;
                }
                let Some(rows) = rows else {
                    let _bubble = show(&text(key, &view), bounds.get(), &view, false);
                    std::future::pending::<()>().await;
                    return;
                };
                let content = comparison::table(&rows, view.mtm());
                let bubble = show(&content, bounds.get(), &view, true);
                // Allow the pointer to cross the gap between the icon and the scroll view.
                let mut outside = false;
                while bubble.0.isShown() {
                    executor.timer(Duration::from_millis(100)).await;
                    let inside = hovered.as_ref().is_some_and(|h| h.get())
                        || content.window().is_some_and(|w| {
                            let point = w.mouseLocationOutsideOfEventStream();
                            let size = w.frame().size;
                            point.x >= 0.
                                && point.y >= 0.
                                && point.x < size.width
                                && point.y < size.height
                        });
                    if outside && !inside {
                        break;
                    }
                    outside = !inside;
                }
            });
            *slot(this) = Some(Hint {
                key,
                over,
                _hover: task,
            });
        }));
    div()
        .flex_none()
        .on_children_prepainted(move |children, _, _| anchor.set(children[0]))
        .child(button)
}
