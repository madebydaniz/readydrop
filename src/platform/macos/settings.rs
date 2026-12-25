use std::cell::Cell;

use gpui::{Bounds, Context, Pixels, Window};
use objc2::{
    DefinedClass, MainThreadOnly, Message, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject, sel,
};
use objc2_app_kit::{
    NSButton, NSColor, NSControlTextEditingDelegate, NSFont, NSPopover, NSPopoverBehavior,
    NSSwitch, NSTextAlignment, NSTextField, NSTextFieldDelegate, NSView, NSViewController,
    NSWindowCollectionBehavior,
};
use objc2_foundation::{
    MainThreadMarker, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRectEdge,
    NSSize, NSString, ns_string,
};

use crate::{
    i18n::{self, tr},
    settings::{COLORS, Settings},
};

fn shelf_behavior(
    mut flags: NSWindowCollectionBehavior,
    own_space: bool,
) -> NSWindowCollectionBehavior {
    use NSWindowCollectionBehavior as Behavior;
    flags.remove(
        Behavior::Transient
            | Behavior::Stationary
            | Behavior::MoveToActiveSpace
            | Behavior::FullScreenPrimary
            | Behavior::FullScreenNone,
    );
    flags.insert(Behavior::Managed | Behavior::FullScreenAuxiliary);
    flags.set(Behavior::CanJoinAllSpaces, !own_space);
    flags
}

pub fn keep_in_space(window: &Window, enabled: bool) {
    if let Some(native) = super::view(window).and_then(NSView::window) {
        native.setCollectionBehavior(shelf_behavior(native.collectionBehavior(), enabled));
    }
}

#[test]
fn shelf_is_managed_in_both_space_modes() {
    use NSWindowCollectionBehavior as B;
    let base = B::FullScreenAuxiliary | B::Managed | B::IgnoresCycle;
    for conflict in [B::Transient, B::Stationary] {
        let own = shelf_behavior(conflict | B::MoveToActiveSpace | B::IgnoresCycle, true);
        assert_eq!(own, base);
        let all = shelf_behavior(own, false);
        assert_eq!(all, base | B::CanJoinAllSpaces);
        assert_eq!(shelf_behavior(all, true), own);
    }
}

struct Controls {
    name: Retained<NSTextField>,
    swatches: Vec<Retained<NSButton>>,
    color: Cell<usize>,
    pin: Retained<NSSwitch>,
    space: Retained<NSSwitch>,
    change: Box<dyn Fn(Settings)>,
}

impl Controls {
    fn apply(&self) {
        (self.change)(Settings {
            name: self.name.stringValue().to_string(),
            color: self.color.get(),
            pinned: self.pin.state() != 0,
            own_space: self.space.state() != 0,
        });
    }

    fn highlight(&self) {
        for (index, button) in self.swatches.iter().enumerate() {
            if let Some(layer) = button.layer() {
                layer.setBorderWidth(if index == self.color.get() { 2. } else { 0. });
            }
        }
    }
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Controls]
    struct ReadyDropSettingsTarget;

    unsafe impl NSObjectProtocol for ReadyDropSettingsTarget {}
    unsafe impl NSTextFieldDelegate for ReadyDropSettingsTarget {}
    unsafe impl NSControlTextEditingDelegate for ReadyDropSettingsTarget {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            self.ivars().apply();
        }
    }

    impl ReadyDropSettingsTarget {
        #[unsafe(method(selectColor:))]
        fn select_color(&self, button: &NSButton) {
            self.ivars().color.set(button.tag() as usize);
            self.ivars().highlight();
            self.ivars().apply();
        }

        #[unsafe(method(toggleOption:))]
        fn toggle(&self, _: &NSSwitch) {
            self.ivars().apply();
        }
    }
);

fn rect(x: f64, top: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(
        NSPoint::new(
            if i18n::rtl() { 320. - x - width } else { x },
            286. - top - height,
        ),
        NSSize::new(width, height),
    )
}

fn label(view: &NSView, title: &str, top: f64) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(&tr(title)), view.mtm());
    field.sizeToFit();
    let limit = if matches!(title, "name" | "color") {
        86.
    } else {
        216.
    };
    field.setFrame(rect(28., top, field.frame().size.width.min(limit), 19.));
    view.addSubview(&field);
    field
}

fn toggle(view: &NSView, title: &str, top: f64, on: bool) -> Retained<NSSwitch> {
    label(view, title, top + 2.);
    let switch = NSSwitch::initWithFrame(NSSwitch::alloc(view.mtm()), rect(251., top, 40., 24.));
    switch.setState(on.into());
    switch.setToolTip(Some(&NSString::from_str(&tr(title))));
    view.addSubview(&switch);
    switch
}

pub(super) fn swatch(view: &NSView, index: usize, color: u32, frame: NSRect) -> Retained<NSButton> {
    let button = NSButton::initWithFrame(NSButton::alloc(view.mtm()), frame);
    button.setTitle(ns_string!(""));
    button.setBordered(false);
    button.setTag(index as isize);
    button.setToolTip(Some(&NSString::from_str(&tr(
        crate::settings::COLOR_NAMES[index]
    ))));
    button.setWantsLayer(true);
    if let Some(layer) = button.layer() {
        let channel = |shift: u32| f64::from((color >> shift) & 255) / 255.;
        let fill =
            NSColor::colorWithSRGBRed_green_blue_alpha(channel(16), channel(8), channel(0), 1.);
        layer.setBackgroundColor(Some(&fill.CGColor()));
        layer.setBorderColor(Some(&NSColor::controlAccentColor().CGColor()));
        layer.setCornerRadius(frame.size.width / 2.);
    }
    view.addSubview(&button);
    button
}

// Text fields and buttons hold weak delegate and target references.
pub struct Popover {
    popover: Retained<NSPopover>,
    _target: Retained<ReadyDropSettingsTarget>,
}

impl Popover {
    pub fn is_shown(&self) -> bool {
        self.popover.isShown()
    }
}

impl Drop for Popover {
    fn drop(&mut self) {
        self.popover.close();
    }
}

pub fn show<V: 'static>(
    settings: &Settings,
    button: Bounds<Pixels>,
    window: &Window,
    cx: &mut Context<V>,
    apply: fn(&mut V, Settings, &mut Window, &mut Context<V>),
) -> Option<Popover> {
    let mtm = MainThreadMarker::new()?;
    let anchor = super::view(window)?.retain();
    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., 320., 286.));
    for (top, height) in [(20., 40.), (70., 80.), (160., 76.)] {
        let group = NSView::initWithFrame(NSView::alloc(mtm), rect(20., top, 280., height));
        group.setWantsLayer(true);
        if let Some(layer) = group.layer() {
            layer.setCornerRadius(11.);
            // CALayer stores a resolved CGColor, so use the shared translucent
            // card tint over the native popover instead of freezing a label color.
            let tint = gpui::rgba(crate::ui::theme::CARD);
            let color = NSColor::colorWithSRGBRed_green_blue_alpha(
                tint.r.into(),
                tint.g.into(),
                tint.b.into(),
                tint.a.into(),
            );
            layer.setBackgroundColor(Some(&color.CGColor()));
        }
        view.addSubview(&group);
    }
    label(&view, "name", 31.);
    let name = NSTextField::textFieldWithString(&NSString::from_str(&settings.name), mtm);
    if i18n::rtl() {
        name.setAlignment(NSTextAlignment::Right);
    }
    name.setPlaceholderString(Some(&NSString::from_str(&tr("shelf-name"))));
    name.setFrame(rect(120., 28., 170., 24.));
    view.addSubview(&name);
    label(&view, "color", 81.);
    let swatches = COLORS
        .into_iter()
        .enumerate()
        .map(|(i, color)| {
            let x = 119. + (i % 5) as f64 * 36.;
            let top = 79. + (i / 5) as f64 * 36.;
            swatch(&view, i, color, rect(x, top, 25., 25.))
        })
        .collect();
    let pin = toggle(&view, "pin", 167., settings.pinned);
    let space = toggle(&view, "keep-space", 205., settings.own_space);
    let note = label(&view, "shelf-only", 247.);
    note.setFont(Some(&NSFont::systemFontOfSize(11.)));
    note.sizeToFit();
    let width = note.frame().size.width.min(292.);
    note.setFrame(rect((320. - width) / 2., 247., width, 17.));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));

    let app = window.to_async(cx);
    let owner = cx.weak_entity();
    let change = move |settings| {
        let owner = owner.clone();
        app.spawn(async move |cx| {
            let _ = cx.update(|window, cx| {
                let _ = owner.update(cx, |shelf, cx| apply(shelf, settings, window, cx));
            });
        })
        .detach();
    };
    let target = ReadyDropSettingsTarget::alloc(mtm).set_ivars(Controls {
        name,
        swatches,
        color: Cell::new(settings.color),
        pin,
        space,
        change: Box::new(change),
    });
    let target: Retained<ReadyDropSettingsTarget> = unsafe { msg_send![super(target), init] };
    let controls = target.ivars();
    controls.highlight();
    // The target stays alive with the popover and the actions match their sending controls.
    unsafe {
        controls
            .name
            .setDelegate(Some(ProtocolObject::from_ref(&*target)));
        for button in &controls.swatches {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(selectColor:)));
        }
        for switch in [&controls.pin, &controls.space] {
            switch.setTarget(Some(&target));
            switch.setAction(Some(sel!(toggleOption:)));
        }
    }
    let controller = NSViewController::new(mtm);
    controller.setView(&view);
    let popover = NSPopover::new(mtm);
    popover.setBehavior(NSPopoverBehavior::Transient);
    popover.setContentViewController(Some(&controller));
    popover.setContentSize(view.frame().size);
    let popup = popover.clone();
    let name = controls.name.clone();
    cx.foreground_executor()
        .spawn(async move {
            if anchor.window().is_some() {
                let y = if anchor.isFlipped() {
                    f64::from(button.origin.y)
                } else {
                    anchor.bounds().size.height - f64::from(button.bottom())
                };
                let rect = NSRect::new(
                    NSPoint::new(button.origin.x.into(), y),
                    NSSize::new(button.size.width.into(), button.size.height.into()),
                );
                let edge = if i18n::rtl() {
                    NSRectEdge::MaxX
                } else {
                    NSRectEdge::MinX
                };
                popup.showRelativeToRect_ofView_preferredEdge(rect, &anchor, edge);
                unsafe { name.selectText(None) };
            }
        })
        .detach();
    Some(Popover {
        popover,
        _target: target,
    })
}
