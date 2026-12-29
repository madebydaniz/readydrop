use crate::content::{Offer, Store};
use gpui::{App, AppContext, ClipboardEntry, ClipboardItem, ExternalPaths, Task};
use std::io;

pub(crate) type Import = Task<io::Result<Option<ExternalPaths>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub(crate) enum Access {
    Default,
    Ask,
    AlwaysAllow,
    AlwaysDeny,
}

#[cfg(test)]
pub(crate) struct TestAccess(pub Option<Access>);
#[cfg(test)]
impl gpui::Global for TestAccess {}

// Reading the policy must never request the clipboard contents.
pub(crate) fn access(_cx: &App) -> Option<Access> {
    #[cfg(test)]
    if let Some(policy) = _cx.try_global::<TestAccess>() {
        return policy.0;
    }
    #[cfg(target_os = "macos")]
    if objc2::available!(macos = 15.4) {
        use objc2_app_kit::{NSPasteboard, NSPasteboardAccessBehavior as Behavior};
        // AppKit can return nil outside an interactive login session.
        let board: Option<objc2::rc::Retained<NSPasteboard>> =
            unsafe { objc2::msg_send![objc2::class!(NSPasteboard), generalPasteboard] };
        return match board?.accessBehavior() {
            Behavior::Default => Some(Access::Default),
            Behavior::Ask => Some(Access::Ask),
            Behavior::AlwaysAllow => Some(Access::AlwaysAllow),
            Behavior::AlwaysDeny => Some(Access::AlwaysDeny),
            _ => None,
        };
    }
    None
}

pub(crate) fn manage(expected: Access, cx: &mut App) {
    if matches!(expected, Access::Ask | Access::AlwaysDeny) && access(cx) == Some(expected) {
        cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Pasteboard");
    }
}

fn portable(item: ClipboardItem) -> Offer {
    let mut offer = Offer::default();
    for entry in item.into_entries() {
        match entry {
            ClipboardEntry::ExternalPaths(files) => offer.files.extend(files.0),
            ClipboardEntry::Image(image) => offer.image = Some(image.bytes().to_vec()),
            ClipboardEntry::String(string) => {
                #[cfg(target_os = "linux")]
                if let Some(paths) = super::linux::file_uris(string.text.lines()) {
                    offer.files.extend(paths.0);
                    continue;
                }
                offer.text.get_or_insert_default().push_str(&string.text);
            }
        }
    }
    offer
}

pub fn read(cx: &App) -> Import {
    #[cfg(target_os = "macos")]
    if !cx.is_test() {
        return import(
            super::macos::clipboard::read(&objc2_app_kit::NSPasteboard::generalPasteboard()),
            cx,
        );
    }
    #[cfg(target_os = "linux")]
    if !cx.is_test() {
        if cx.compositor_name() == "Wayland" {
            return cx.spawn(async move |cx| {
                let offers = cx
                    .background_spawn(async { super::linux::wayland_clipboard() })
                    .await;
                cx.update(|cx| {
                    let offer = super::linux::resolve_wayland(
                        offers,
                        std::env::var("DISPLAY").ok().as_deref(),
                        super::linux::x11_clipboard,
                    );
                    match offer {
                        Some(offer) => import(vec![offer], cx),
                        None => fallback(cx),
                    }
                })
                .await
            });
        }
        if cx.compositor_name() == "X11"
            && let Some(offer) = super::linux::x11_clipboard()
        {
            return import(vec![offer], cx);
        }
    }
    fallback(cx)
}

fn fallback(cx: &App) -> Import {
    import(
        cx.read_from_clipboard().map(portable).into_iter().collect(),
        cx,
    )
}

pub fn import(offers: Vec<Offer>, cx: &App) -> Import {
    if offers.is_empty() {
        return Task::ready(Ok(None));
    }
    if offers.iter().all(|o| !o.files.is_empty()) {
        return Task::ready(Ok(Some(ExternalPaths(
            offers.into_iter().flat_map(|o| o.files).collect(),
        ))));
    }
    let store = cx.try_global::<Store>().cloned();
    cx.background_spawn(async move {
        let store = store.ok_or_else(|| io::Error::other("Missing shelf storage"))?;
        let paths = store.import(offers)?;
        Ok(Some(ExternalPaths(paths.into_iter().collect())))
    })
}
use crate::content::{Output, Value};
use crate::shelf::Source;
use gpui::{Image, ImageFormat, Window};

pub(crate) fn copy(
    sources: Vec<Source>,
    window: &mut Window,
    cx: &mut gpui::Context<crate::ShelfWindow>,
) {
    if sources.is_empty() {
        return;
    }
    let snapshot = cx.background_spawn(async move {
        sources
            .iter()
            .map(Output::read)
            .collect::<io::Result<Vec<_>>>()
    });
    cx.spawn_in(window, async move |owner, cx| {
        let items = snapshot.await;
        let _ = owner.update_in(cx, |_, window, cx| {
            if let Err(e) = items.and_then(|items| write(items, cx)) {
                crate::warn(window, cx, "transfer-failed", &e.to_string());
            }
        });
    })
    .detach();
}

fn write(items: Vec<Output>, cx: &mut App) -> io::Result<()> {
    if !cx.is_test() {
        #[cfg(target_os = "macos")]
        return super::macos::clipboard::write(&items);
        #[cfg(target_os = "linux")]
        if !items
            .iter()
            .all(|item| matches!(item.value, Value::Text(_)))
        {
            return super::linux::copy(&items, cx);
        }
        #[cfg(windows)]
        if Output::text(&items).is_none()
            && !matches!(
                &items[..],
                [Output {
                    value: Value::Png(_),
                    ..
                }]
            )
        {
            return super::windows::copy_files(&items);
        }
    }
    let item = if let Some(text) = Output::text(&items) {
        ClipboardItem::new_string(text)
    } else if let [
        Output {
            value: Value::Png(bytes),
            ..
        },
    ] = &items[..]
    {
        ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes.clone()))
    } else {
        ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                items.into_iter().map(|o| o.path).collect(),
            ))],
        }
    };
    cx.write_to_clipboard(item);
    Ok(())
}
