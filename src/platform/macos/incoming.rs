use std::{
    cell::Cell,
    ptr::{self, NonNull},
    rc::Rc,
};

use block2::StackBlock;
use gpui::{App, AsyncWindowContext, MouseButton, MouseUpEvent, PlatformInput, Window, point, px};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, ProtocolObject},
};
use objc2_app_kit::{
    NSCIImageRep, NSDragOperation, NSDraggingDestination, NSDraggingFormation, NSDraggingInfo,
    NSDraggingItem, NSDraggingItemEnumerationOptions, NSDraggingSource, NSImage, NSView,
    NSWorkspace,
};
use objc2_core_image::CIImage;
use objc2_foundation::{NSArray, NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSURL};

type DragInfo = ProtocolObject<dyn NSDraggingInfo>;

define_class!(
    #[unsafe(super = NSView)]
    #[ivars = AsyncWindowContext]
    struct ReadyDropDestination;

    unsafe impl NSObjectProtocol for ReadyDropDestination {}

    unsafe impl NSDraggingSource for ReadyDropDestination {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn mask(
            &self,
            _: &objc2_app_kit::NSDraggingSession,
            _: objc2_app_kit::NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _: &objc2_app_kit::NSDraggingSession, _: NSPoint, _: NSDragOperation) {
            let _ = self.ivars().clone().update(|window, cx| {
                cx.stop_active_drag(window);
            });
        }
    }

    // Keep GPUI's file decoding, hover handling and drag cleanup on its panel.
    unsafe impl NSDraggingDestination for ReadyDropDestination {
        #[unsafe(method(draggingEntered:))]
        fn entered(&self, sender: &DragInfo) -> NSDragOperation {
            if self.is_source(sender) {
                return NSDragOperation::None;
            }
            if super::clipboard::rich(&sender.draggingPasteboard()) {
                return NSDragOperation::Copy;
            }
            self.window().map_or(NSDragOperation::None, |panel| unsafe {
                msg_send![&*panel, draggingEntered: sender]
            })
        }

        #[unsafe(method(draggingUpdated:))]
        fn moved(&self, sender: &DragInfo) -> NSDragOperation {
            if self.is_source(sender) {
                return NSDragOperation::None;
            }
            if super::clipboard::rich(&sender.draggingPasteboard()) {
                return NSDragOperation::Copy;
            }
            self.window().map_or(NSDragOperation::None, |panel| unsafe {
                msg_send![&*panel, draggingUpdated: sender]
            })
        }

        #[unsafe(method(draggingExited:))]
        fn exited(&self, sender: Option<&DragInfo>) {
            if let Some(panel) = self.window() {
                unsafe {
                    let _: () = msg_send![&*panel, draggingExited: sender];
                }
            }
        }

        #[unsafe(method(performDragOperation:))]
        fn dropped(&self, sender: &DragInfo) -> bool {
            let board = sender.draggingPasteboard();
            if self.is_source(sender) {
                false
            } else if super::clipboard::rich(&board) {
                let offers = super::clipboard::read(&board);
                self.ivars()
                    .clone()
                    .update(|window, cx| {
                        let Some(owner) = window.root::<crate::ShelfWindow>().flatten() else {
                            return false;
                        };
                        let task = crate::platform::clipboard::import(offers, cx);
                        owner.update(cx, |shelf, cx| shelf.receive(task, true, window, cx));
                        true
                    })
                    .unwrap_or(false)
            } else {
                let location = self.convertPoint_fromView(sender.draggingLocation(), None);
                self.ivars()
                    .clone()
                    .update(|window, cx| submit(window, cx, location))
                    .unwrap_or(false)
            }
        }

        #[unsafe(method(concludeDragOperation:))]
        fn concluded(&self, sender: Option<&DragInfo>) {
            self.draggingExited(sender);
        }

        #[unsafe(method(updateDraggingItemsForDrag:))]
        fn preview(&self, sender: Option<&DragInfo>) {
            if let Some(sender) = sender {
                update(self, sender);
            }
        }
    }
);

impl ReadyDropDestination {
    fn is_source(&self, sender: &DragInfo) -> bool {
        sender
            .draggingSource()
            .as_deref()
            .and_then(|source| source.downcast_ref::<Self>())
            .is_some_and(|source| std::ptr::eq(source, self))
    }
}

pub(crate) fn start_drag(sources: &[crate::shelf::Source], window: &Window) -> std::io::Result<()> {
    use crate::content::Output;
    use objc2_app_kit::NSApplication;
    let missing = || std::io::Error::other("Missing drag source or event");
    let view = super::view(window).ok_or_else(missing)?;
    let parent = unsafe { view.superview() }.ok_or_else(missing)?;
    let source = parent
        .downcast_ref::<ReadyDropDestination>()
        .ok_or_else(missing)?;
    let event = NSApplication::sharedApplication(view.mtm())
        .currentEvent()
        .ok_or_else(missing)?;
    let items = sources
        .iter()
        .map(Output::read)
        .collect::<std::io::Result<Vec<_>>>()?;
    let writers = super::clipboard::representations(&items, true)?;
    let point = view.convertPoint_fromView(event.locationInWindow(), None);
    let mut visuals = Vec::new();
    for (i, (writer, item)) in writers.iter().zip(&items).enumerate() {
        let drag = NSDraggingItem::initWithPasteboardWriter(
            NSDraggingItem::alloc(),
            ProtocolObject::from_ref(&**writer),
        );
        let path = NSURL::from_file_path(&item.path)
            .and_then(|u| u.path())
            .ok_or_else(missing)?;
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
        let offset = i.min(2) as f64 * 5.;
        let rect = NSRect::new(
            NSPoint::new(point.x - 16. + offset, point.y - 16. - offset),
            NSSize::new(32., 32.),
        );
        unsafe { drag.setDraggingFrame_contents(rect, Some(&icon)) };
        visuals.push(drag);
    }
    view.beginDraggingSessionWithItems_event_source(
        &NSArray::from_retained_slice(&visuals),
        &event,
        ProtocolObject::from_ref(source),
    );
    Ok(())
}

pub(super) fn install(view: &NSView, content: &NSView, cx: AsyncWindowContext) {
    // An ancestor receives file drags without covering GPUI's mouse and keyboard target.
    let target = ReadyDropDestination::alloc(view.mtm()).set_ivars(cx);
    let target: Retained<ReadyDropDestination> =
        unsafe { msg_send![super(target), initWithFrame: view.frame()] };
    target.setAutoresizingMask(view.autoresizingMask());
    target.registerForDraggedTypes(&super::clipboard::types());
    content.addSubview(&target);
    target.addSubview(view);
    if let Some(panel) = view.window() {
        panel.makeFirstResponder(Some(view));
    }
}

// GPUI 0.3 activates the entire app on FileDropEvent::Submit. Dispatch its equivalent
// mouse release directly so Finder stays active and the normal on_drop handler runs.
fn submit(window: &mut Window, cx: &mut App, location: NSPoint) -> bool {
    if !cx.has_active_drag() {
        return false;
    }
    let position = point(
        px(location.x as f32),
        window.viewport_size().height - px(location.y as f32),
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Default::default(),
            click_count: 1,
        }),
        cx,
    );
    true
}

fn update(view: &NSView, sender: &DragInfo) {
    if sender.draggingSource().is_some() {
        return;
    }
    let center = view.convertPoint_fromView(sender.draggingLocation(), None);
    let count = Rc::new(Cell::new(0));
    let files = count.clone();
    let block = StackBlock::new(
        move |item: NonNull<NSDraggingItem>, _: isize, _: NonNull<Bool>| {
            // AppKit owns the item for the duration of this synchronous enumeration.
            let item = unsafe { item.as_ref() };
            if let Some(url) = item
                .item()
                .downcast_ref::<NSURL>()
                .filter(|url| url.isFileURL())
            {
                let index = files.get();
                show_icon(item, url, center, index);
                files.set(index + 1);
            }
        },
    );
    sender.setDraggingFormation(NSDraggingFormation::None);
    // NSURL supports NSPasteboardReading. AppKit animates these changes and reverts them on exit.
    unsafe {
        sender.enumerateDraggingItemsWithOptions_forView_classes_searchOptions_usingBlock(
            NSDraggingItemEnumerationOptions::empty(),
            Some(view),
            &NSArray::from_slice(&[NSURL::class()]),
            &NSDictionary::new(),
            &block,
        );
    }
    // AppKit draws the cursor badge independently of the visible preview layers.
    if count.get() > 1 {
        sender.setNumberOfValidItemsForDrop(count.get());
    }
}

fn show_icon(item: &NSDraggingItem, url: &NSURL, center: NSPoint, index: isize) {
    // Only the front three icons are visible. Keep every file in the drop payload.
    if index >= 3 {
        unsafe { item.setImageComponentsProvider(None) };
        return;
    }
    let Some(path) = url.path() else { return };
    // Reading imageComponents here can cache Finder's label even after replacing the provider.
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    let side = 96.;
    let offset = index as f64 * 8.;
    let origin = NSPoint::new(center.x - side / 2., center.y - side / 2. - offset);
    let frame = NSRect::new(origin, NSSize::new(side, side));
    let image = softened(&icon, frame.size).unwrap_or(icon);
    // A single icon component lets AppKit fade out Finder's separate filename component.
    unsafe { item.setDraggingFrame_contents(frame, Some(&image)) };
}

fn softened(icon: &NSImage, size: NSSize) -> Option<Retained<NSImage>> {
    // Scale the blur to the source bitmap so different Finder icon sizes look alike.
    let blurred = unsafe {
        let bitmap = icon.CGImageForProposedRect_context_hints(ptr::null_mut(), None, None)?;
        let image = CIImage::imageWithCGImage(&bitmap);
        let bounds = image.extent();
        image
            .imageByApplyingGaussianBlurWithSigma(1.6 * bounds.size.width / size.width)
            .imageByCroppingToRect(bounds)
    };
    let result = NSImage::initWithSize(NSImage::alloc(), size);
    result.addRepresentation(&NSCIImageRep::imageRepWithCIImage(&blurred));
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ShelfWindow, panel_size};
    use gpui::{ExternalPaths, FileDropEvent, TestAppContext};
    use objc2_app_kit::{
        NSDraggingImageComponent, NSDraggingImageComponentIconKey, NSDraggingImageComponentLabelKey,
    };
    use objc2_foundation::ns_string;

    #[gpui::test]
    fn consecutive_external_drops_release_each_drag_once(cx: &mut TestAppContext) {
        let (shelf, cx) = cx.add_window_view(ShelfWindow::new);
        cx.simulate_resize(panel_size(false));
        let first = tempfile::NamedTempFile::new().unwrap();
        let second = tempfile::NamedTempFile::new().unwrap();
        let position = point(px(90.), px(60.));
        let location = NSPoint::new(90., panel_size(false).height.as_f32() as f64 - 60.);
        let enter = |file: &tempfile::NamedTempFile| FileDropEvent::Entered {
            position,
            paths: ExternalPaths([file.path().to_owned()].into_iter().collect()),
        };

        cx.simulate_event(enter(&first));
        cx.simulate_event(FileDropEvent::Exited);
        assert!(!cx.update(|window, cx| submit(window, cx, location)));
        assert!(shelf.read_with(cx, |s, _| s.shelf.items.is_empty()));
        for file in [&first, &second] {
            cx.simulate_event(enter(file));
            cx.simulate_event(FileDropEvent::Pending { position });
            assert!(cx.update(|window, cx| submit(window, cx, location)));
            assert!(!cx.update(|_, cx| cx.has_active_drag()));
            cx.simulate_event(FileDropEvent::Exited);
        }
        cx.run_until_parked();
        assert_eq!(
            shelf.read_with(cx, |s, _| s.shelf.batch_paths()),
            [first, second].map(|f| (f.path().to_owned(), false))
        );
    }

    #[test]
    fn finder_preview_replaces_the_label_and_keeps_the_file_url() {
        let path = ns_string!("/tmp/Example.txt");
        let url = NSURL::fileURLWithPath(path);
        let item = NSDraggingItem::initWithPasteboardWriter(
            NSDraggingItem::alloc(),
            ProtocolObject::from_ref(&*url),
        );
        let icon = NSWorkspace::sharedWorkspace().iconForFile(path);
        let components = [unsafe { NSDraggingImageComponentIconKey }, unsafe {
            NSDraggingImageComponentLabelKey
        }]
        .map(|key| {
            let part = NSDraggingImageComponent::draggingImageComponentWithKey(key);
            unsafe { part.setContents(Some(&icon)) };
            part
        });
        let parts = NSArray::from_retained_slice(&components);
        let provider = StackBlock::new(move || NonNull::from(&*parts));
        unsafe { item.setImageComponentsProvider(Some(&provider)) };

        show_icon(&item, &url, NSPoint::new(70., 80.), 0);

        let frame = item.draggingFrame();
        assert_eq!(frame.size, NSSize::new(96., 96.));
        assert_eq!(frame.origin, NSPoint::new(22., 32.));
        assert_eq!(item.item().downcast_ref::<NSURL>(), Some(&*url));
        assert_blurred_icon(&item);
    }

    fn assert_blurred_icon(item: &NSDraggingItem) {
        let parts = item.imageComponents().unwrap();
        assert_eq!(parts.len(), 1);
        let part = parts.firstObject().unwrap();
        assert_eq!(*part.key(), *unsafe { NSDraggingImageComponentIconKey });
        let image = part.contents().unwrap().downcast::<NSImage>().unwrap();
        assert!(
            image
                .representations()
                .iter()
                .any(|rep| rep.downcast_ref::<NSCIImageRep>().is_some())
        );
    }

    #[test]
    fn multi_file_preview_stacks_blurred_icons_without_dropping_urls() {
        let center = NSPoint::new(70., 80.);
        for index in 0..5 {
            let url = NSURL::fileURLWithPath(ns_string!("/tmp/Example.png"));
            let item = NSDraggingItem::initWithPasteboardWriter(
                NSDraggingItem::alloc(),
                ProtocolObject::from_ref(&*url),
            );
            show_icon(&item, &url, center, index);
            assert_eq!(item.item().downcast_ref::<NSURL>(), Some(&*url));
            if index < 3 {
                assert_eq!(
                    item.draggingFrame().origin,
                    NSPoint::new(22., 32. - 8. * index as f64)
                );
                assert_blurred_icon(&item);
            } else {
                assert!(item.imageComponents().is_none_or(|parts| parts.is_empty()));
            }
        }
    }
}
