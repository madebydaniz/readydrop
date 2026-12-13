use std::{
    cell::Cell,
    ptr::{self, NonNull},
    rc::Rc,
};

use block2::StackBlock;
use objc2::{
    AnyThread, ClassType, ffi,
    rc::Retained,
    runtime::{Bool, Imp, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSCIImageRep, NSDraggingFormation, NSDraggingInfo, NSDraggingItem,
    NSDraggingItemEnumerationOptions, NSImage, NSWindow, NSWorkspace,
};
use objc2_core_image::CIImage;
use objc2_foundation::{NSArray, NSDictionary, NSPoint, NSRect, NSSize, NSURL};

type DragInfo = ProtocolObject<dyn NSDraggingInfo>;
type Update = extern "C-unwind" fn(&NSWindow, Sel, Option<&DragInfo>);

pub(super) fn install(window: &NSWindow) {
    // GPUI handles the drop on its panel but doesn't expose AppKit's preview callback.
    let class = window.class();
    if class.name() != c"GPUIPanel" {
        return;
    }
    // Only add this optional selector to GPUI's panel class in our process. class_addMethod
    // leaves existing handlers alone. The IMP signature matches void (id, SEL, id).
    unsafe {
        ffi::class_addMethod(
            ptr::from_ref(class).cast_mut(),
            sel!(updateDraggingItemsForDrag:),
            std::mem::transmute::<Update, Imp>(update),
            c"v@:@".as_ptr(),
        );
    }
}

extern "C-unwind" fn update(window: &NSWindow, _: Sel, sender: Option<&DragInfo>) {
    let (Some(sender), Some(view)) = (sender, window.contentView()) else {
        return;
    };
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
            Some(&view),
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
    use objc2_app_kit::{
        NSDraggingImageComponent, NSDraggingImageComponentIconKey, NSDraggingImageComponentLabelKey,
    };
    use objc2_foundation::ns_string;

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
