pub(super) mod files;
#[cfg(local_model)]
pub(super) mod naming;
pub(crate) mod prompt;
pub(super) mod properties;

pub(crate) fn start_drag(
    paths: &gpui::FileDragPaths,
    _: &[crate::shelf::Source],
    window: &gpui::Window,
    _: &mut gpui::App,
) -> Result<(), Box<dyn std::error::Error>> {
    let files = paths
        .entries()
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    drag::start_drag(
        window,
        drag::DragItem::Files(files),
        drag::Image::Raw(Vec::new()),
        |_, _| {},
        drag::Options::default(),
    )
    .map_err(Into::into)
}
pub(super) fn copy_files(items: &[crate::content::Output]) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::CF_HDROP,
        },
        UI::{Input::KeyboardAndMouse::GetActiveWindow, Shell::DROPFILES},
    };
    let mut names = Vec::new();
    for item in items {
        names.extend(item.path.as_os_str().encode_wide());
        names.push(0u16);
    }
    names.push(0);
    let offset = size_of::<DROPFILES>();
    let header = DROPFILES {
        pFiles: offset as u32,
        fWide: true.into(),
        ..Default::default()
    };
    // CF_HDROP is a DROPFILES header followed by double-NUL-terminated UTF-16 paths.
    // The clipboard owns the allocation only after a successful SetClipboardData.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, offset + size_of_val(names.as_slice()))?;
        let result = (|| -> windows::core::Result<()> {
            let ptr = GlobalLock(block).cast::<u8>();
            if ptr.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            ptr.cast::<DROPFILES>().write_unaligned(header);
            std::ptr::copy_nonoverlapping(names.as_ptr(), ptr.add(offset).cast(), names.len());
            let _ = GlobalUnlock(block);
            OpenClipboard(Some(GetActiveWindow()))?;
            let result = EmptyClipboard()
                .and_then(|_| SetClipboardData(CF_HDROP.0.into(), Some(HANDLE(block.0))));
            let _ = CloseClipboard();
            result.map(|_| ())
        })();
        if result.is_err() {
            let _ = GlobalFree(Some(block));
        }
        result.map_err(std::io::Error::other)
    }
}
