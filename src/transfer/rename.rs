use std::{io, path::Path};

#[cfg(unix)]
pub(super) fn rename_new(source: &Path, dest: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        source,
        CWD,
        dest,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(windows)]
pub(super) fn rename_new(source: &Path, dest: &Path) -> io::Result<()> {
    use windows::{
        Win32::Foundation::ERROR_NOT_SAME_DEVICE,
        Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW},
        core::{HRESULT, HSTRING},
    };
    // The paths stay alive through the call. Zero flags disallow replacement and copy fallback.
    unsafe {
        MoveFileExW(
            &HSTRING::from(source),
            &HSTRING::from(dest),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map_err(|error| {
        if error.code() == HRESULT::from_win32(ERROR_NOT_SAME_DEVICE.0) {
            io::ErrorKind::CrossesDevices.into()
        } else {
            io::Error::other(error)
        }
    })
}
