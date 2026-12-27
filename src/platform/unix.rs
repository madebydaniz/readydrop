use std::{io, path::Path};

pub(crate) fn rename_new(source: &Path, dest: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        source,
        CWD,
        dest,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn copy_link(source: &Path, dest: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(source)?, dest)
}

// 7-Zip stores ordinary Unix mode bits above the DOS attributes, flagged with 0x8000.
pub(crate) fn archive_attributes(meta: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode() & 0o777;
    let (kind, dos) = if meta.is_dir() {
        (0o040000, 0x10)
    } else {
        (0o100000, 0x20)
    };
    ((kind | mode) << 16) | 0x8000 | dos | u32::from(mode & 0o222 == 0)
}
