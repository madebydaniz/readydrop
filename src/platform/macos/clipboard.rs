use crate::content::Offer;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeFileURL, NSPasteboardTypePNG,
    NSPasteboardTypeString, NSPasteboardTypeTIFF, NSPasteboardTypeURL,
};
use objc2_foundation::{NSArray, NSString, NSURL, ns_string};

pub(super) fn types() -> Retained<NSArray<NSString>> {
    unsafe {
        NSArray::from_slice(&[
            NSPasteboardTypeFileURL,
            NSPasteboardTypePNG,
            NSPasteboardTypeTIFF,
            ns_string!("public.jpeg"),
            NSPasteboardTypeString,
            NSPasteboardTypeURL,
        ])
    }
}

fn offer(item: &NSPasteboardItem) -> Offer {
    // Read the native item, not the board-wide union of its representations.
    unsafe {
        if let Some(file) = item.stringForType(NSPasteboardTypeFileURL) {
            let path = NSURL::URLWithString(&file).and_then(|u| u.to_file_path());
            return Offer {
                files: path.into_iter().collect(),
                ..Default::default()
            };
        }
        for kind in [
            NSPasteboardTypePNG,
            NSPasteboardTypeTIFF,
            ns_string!("public.jpeg"),
        ] {
            if let Some(data) = item.dataForType(kind) {
                return Offer {
                    image: Some(data.to_vec()),
                    ..Default::default()
                };
            }
        }
        Offer {
            text: item
                .stringForType(NSPasteboardTypeString)
                .map(|s| s.to_string()),
            url: item
                .stringForType(NSPasteboardTypeURL)
                .map(|s| s.to_string()),
            ..Default::default()
        }
    }
}

pub(crate) fn read(board: &NSPasteboard) -> Vec<Offer> {
    board
        .pasteboardItems()
        .map(|items| items.iter().map(|item| offer(&item)).collect())
        .unwrap_or_default()
}

pub(super) fn rich(board: &NSPasteboard) -> bool {
    board.pasteboardItems().is_some_and(|items| {
        items
            .iter()
            .any(|item| unsafe { !item.types().containsObject(NSPasteboardTypeFileURL) })
    })
}
