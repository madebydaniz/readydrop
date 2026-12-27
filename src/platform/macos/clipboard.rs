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
        if item
            .stringForType(ns_string!("com.madebydaniz.readydrop.payload"))
            .is_none()
            && let Some(file) = item.stringForType(NSPasteboardTypeFileURL)
        {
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
        items.iter().any(|item| unsafe {
            !item.types().containsObject(NSPasteboardTypeFileURL)
                || item
                    .types()
                    .containsObject(ns_string!("com.madebydaniz.readydrop.payload"))
        })
    })
}
use crate::content::{Output, Value};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSData;
use std::io;

fn failed() -> io::Error {
    io::Error::other("Pasteboard rejected a representation")
}

pub(super) fn representations(
    items: &[Output],
    drag: bool,
) -> io::Result<Vec<Retained<NSPasteboardItem>>> {
    if !drag
        && items.len() > 1
        && let Some(text) = Output::text(items)
    {
        let item = NSPasteboardItem::new();
        if !item.setString_forType(&NSString::from_str(&text), unsafe {
            NSPasteboardTypeString
        }) {
            return Err(failed());
        }
        return Ok(vec![item]);
    }
    items
        .iter()
        .map(|output| {
            let item = NSPasteboardItem::new();
            let string = |s: &str, t: &NSString| {
                item.setString_forType(&NSString::from_str(s), t)
                    .then_some(())
                    .ok_or_else(failed)
            };
            unsafe {
                match &output.value {
                    Value::File => {}
                    Value::Text(text) => string(text, NSPasteboardTypeString)?,
                    Value::Link(text) => {
                        string(text.trim(), NSPasteboardTypeURL)?;
                        string(text, NSPasteboardTypeString)?;
                    }
                    Value::Png(bytes) => {
                        if !item.setData_forType(&NSData::with_bytes(bytes), NSPasteboardTypePNG) {
                            return Err(failed());
                        }
                    }
                }
                if drag || items.len() > 1 || matches!(output.value, Value::File) {
                    let url = NSURL::from_file_path(&output.path)
                        .and_then(|u| u.absoluteString())
                        .ok_or_else(failed)?;
                    if !matches!(output.value, Value::File) {
                        string("1", ns_string!("com.madebydaniz.readydrop.payload"))?;
                    }
                    if !item.setString_forType(&url, NSPasteboardTypeFileURL) {
                        return Err(failed());
                    }
                }
            }
            Ok(item)
        })
        .collect()
}

pub(crate) fn write(items: &[Output]) -> io::Result<()> {
    let objects = representations(items, false)?;
    let writers: Vec<_> = objects
        .iter()
        .map(|i| ProtocolObject::from_ref(&**i))
        .collect();
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board
        .writeObjects(&NSArray::from_slice(&writers))
        .then_some(())
        .ok_or_else(failed)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_clipboard_and_drag_writers_keep_representations_together() {
        let temp = tempfile::tempdir().unwrap();
        let text = "می\u{200c}نویسم ۱۲۳\nReadyDrop 2026";
        let url = "https://example.org/abc";
        let bytes = include_bytes!("../../../tests/ocr/en.png");
        let items = [
            Value::Text(text.into()),
            Value::Link(url.into()),
            Value::Png(bytes.to_vec()),
            Value::File,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, value)| {
            let path = temp.path().join(format!("{i}.txt"));
            std::fs::write(&path, "keep").unwrap();
            Output { path, value }
        })
        .collect::<Vec<_>>();
        for item in &items[..3] {
            let writers = representations(std::slice::from_ref(item), false).unwrap();
            assert!(unsafe { writers[0].stringForType(NSPasteboardTypeFileURL) }.is_none());
        }
        for drag in [false, true] {
            let writers = representations(&items, drag).unwrap();
            assert_eq!(writers.len(), 4);
            for item in &writers {
                assert!(unsafe { item.stringForType(NSPasteboardTypeFileURL) }.is_some());
            }
            assert_eq!(offer(&writers[0]).text.unwrap(), text);
            assert_eq!(offer(&writers[1]).url.unwrap(), url);
            assert_eq!(offer(&writers[2]).image.unwrap(), bytes);
            assert_eq!(offer(&writers[3]).files, [items[3].path.clone()]);
        }
        let item = NSPasteboardItem::new();
        unsafe {
            assert!(item.setData_forType(&NSData::with_bytes(bytes), NSPasteboardTypePNG));
            assert!(item.setString_forType(&NSString::from_str(url), NSPasteboardTypeURL));
        }
        assert!(item.setString_forType(ns_string!("<img>"), ns_string!("public.html")));
        let chosen = offer(&item);
        assert!(chosen.url.is_none() && chosen.text.is_none() && chosen.image.is_some());
    }
}
