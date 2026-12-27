use std::path::{Path, PathBuf};

use block2::RcBlock;
use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSControlStateValueOn, NSModalResponse,
    NSModalResponseCancel, NSModalResponseOK, NSOpenPanel, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSFileManager, NSString, NSURL};

use crate::{i18n::tr, transfer::Transfer};

pub(crate) async fn choose_path(
    parent: Retained<NSWindow>,
    title: String,
    file: bool,
) -> Result<Option<PathBuf>, String> {
    let failed = || tr("folder-picker-failed");
    if !parent.isVisible() || parent.attachedSheet().is_some() {
        return Err(failed());
    }
    // AppKit can return nil even though the generated binding assumes a panel.
    let panel: Option<Retained<NSOpenPanel>> = unsafe { msg_send![class!(NSOpenPanel), openPanel] };
    let panel = panel.ok_or_else(failed)?;
    panel.setCanChooseDirectories(!file);
    panel.setCanChooseFiles(file);
    panel.setCanCreateDirectories(!file);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&NSString::from_str(&title)));

    let (send, receive) = async_channel::bounded(1);
    let handler = RcBlock::new(move |response: NSModalResponse| {
        let _ = send.try_send(response);
    });
    // The shelf is a popup. An unowned open panel can appear behind it.
    panel.beginSheetModalForWindow_completionHandler(&parent, &handler);
    match receive.recv().await {
        Ok(response) if response == NSModalResponseOK => panel
            .URL()
            .and_then(|url| url.to_file_path())
            .map(Some)
            .ok_or_else(failed),
        Ok(response) if response == NSModalResponseCancel => Ok(None),
        _ => Err(failed()),
    }
}

pub(crate) async fn ask_conflict(
    parent: Retained<NSWindow>,
    message: &str,
    detail: &str,
    labels: &[String],
    apply_all: &str,
) -> Option<(usize, bool)> {
    let alert = NSAlert::new(MainThreadMarker::new()?);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str(detail));
    for (index, label) in labels.iter().enumerate() {
        let button = alert.addButtonWithTitle(&NSString::from_str(label));
        if index == 0 {
            button.setKeyEquivalent(&NSString::from_str("\u{1b}"));
        }
    }
    alert.setShowsSuppressionButton(true);
    let checkbox = alert.suppressionButton()?;
    checkbox.setTitle(&NSString::from_str(apply_all));
    let (send, receive) = async_channel::bounded(1);
    let handler = RcBlock::new(move |response: NSModalResponse| {
        let _ = send.try_send(response);
    });
    alert.beginSheetModalForWindow_completionHandler(&parent, Some(&handler));
    let index = usize::try_from(receive.recv().await.ok()? - NSAlertFirstButtonReturn).ok()?;
    Some((index, checkbox.state() == NSControlStateValueOn))
}

pub(crate) fn execute(action: Transfer, path: &Path, dest: &Path) -> Result<(), String> {
    autoreleasepool(|_| {
        let from = NSURL::from_file_path(path).ok_or_else(|| tr("missing"))?;
        let to = NSURL::from_file_path(dest).ok_or_else(|| tr("missing"))?;
        let manager = NSFileManager::defaultManager();
        match action {
            Transfer::Copy => manager.copyItemAtURL_toURL_error(&from, &to),
            Transfer::Move => manager.moveItemAtURL_toURL_error(&from, &to),
        }
        .map_err(|e| e.localizedDescription().to_string())
    })
}
