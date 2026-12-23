use crate::content::{Offer, Store};
use gpui::{App, AppContext, ClipboardEntry, ClipboardItem, ExternalPaths, Task};
use std::io;

pub(crate) type Import = Task<io::Result<Option<ExternalPaths>>>;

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
    if !cx.is_test()
        && matches!(cx.compositor_name(), "X11" | "Wayland")
        && let Some(paths) = super::linux::x11_clipboard()
    {
        return Task::ready(Ok(Some(paths)));
    }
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
