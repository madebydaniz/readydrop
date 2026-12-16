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
