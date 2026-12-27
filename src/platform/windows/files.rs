use std::{
    fs::{self, File},
    io,
    path::Path,
};

pub(crate) fn rename_new(source: &Path, dest: &Path) -> io::Result<()> {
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

pub(crate) fn open_entry(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    File::options()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}
pub(crate) fn volume_index(file: &File) -> io::Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(io::Error::other)?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if index == 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok((info.dwVolumeSerialNumber.into(), index))
}
pub(crate) fn reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}
pub(crate) fn copy_link(source: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::fs::{FileTypeExt, symlink_dir, symlink_file};
    let target = fs::read_link(source)?;
    if source.symlink_metadata()?.file_type().is_symlink_dir() {
        symlink_dir(target, dest)
    } else {
        symlink_file(target, dest)
    }
}
pub(crate) fn archive_attributes(meta: &fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    // Read-only, hidden, system, directory and archive only.
    meta.file_attributes() & 0x37
}
