use super::Transfer;
use crate::identity::Identity;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(super) fn execute(action: Transfer, source: &Path, dest: &Path) -> Result<(), String> {
    if action == Transfer::Move {
        match rename_new(source, dest) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    staged_copy(action, source, dest).map_err(|e| e.to_string())
}

// Publish the entire item in one no-replace rename, even when two shelves race.
fn staged_copy(action: Transfer, source: &Path, dest: &Path) -> io::Result<()> {
    if dest.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let staging = tempfile::tempdir_in(dest.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let item = staging.path().join("item");
    let mut originals = (action == Transfer::Move).then(Vec::new);
    copy_tree(source, &item, &mut originals)?;
    rename_new(&item, dest)?;
    if let Some(originals) = originals {
        // Remove only entries we actually copied. New children keep their parent alive.
        for original in originals {
            original.remove_if_unchanged()?;
        }
    }
    Ok(())
}

struct Original {
    path: PathBuf,
    id: Identity,
    len: u64,
    modified: Option<SystemTime>,
}

impl Original {
    fn remove_if_unchanged(self) -> io::Result<()> {
        let (id, meta) = Identity::at(&self.path)?;
        if id != self.id
            || (!meta.is_dir() && (meta.len() != self.len || meta.modified().ok() != self.modified))
        {
            return Err(io::Error::other(crate::i18n::tr("arc-changed")));
        }
        if meta.is_dir() {
            fs::remove_dir(self.path)
        } else {
            fs::remove_file(self.path)
        }
    }
}

fn copy_tree(source: &Path, dest: &Path, originals: &mut Option<Vec<Original>>) -> io::Result<()> {
    let (id, meta) = Identity::at(source)?;
    if meta.is_symlink() {
        copy_link(source, dest)?;
    } else if meta.is_dir() {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            // Never recurse into a junction and remove files outside the selected tree.
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(io::ErrorKind::Unsupported.into());
            }
        }
        fs::create_dir(dest)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &dest.join(entry.file_name()), originals)?;
        }
        fs::set_permissions(dest, meta.permissions())?;
    } else if meta.is_file() {
        // Two distinct names can collide on a case-insensitive destination.
        fs::File::create_new(dest)?;
        fs::copy(source, dest)?;
    } else {
        return Err(io::ErrorKind::Unsupported.into());
    }
    if let Some(originals) = originals {
        originals.push(Original {
            path: source.to_owned(),
            id,
            len: meta.len(),
            modified: meta.modified().ok(),
        });
    }
    Ok(())
}

#[cfg(unix)]
fn copy_link(source: &Path, dest: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(source)?, dest)
}

#[cfg(windows)]
fn copy_link(source: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::fs::{FileTypeExt, symlink_dir, symlink_file};
    let target = fs::read_link(source)?;
    if source.symlink_metadata()?.file_type().is_symlink_dir() {
        symlink_dir(target, dest)
    } else {
        symlink_file(target, dest)
    }
}

#[cfg(unix)]
fn rename_new(source: &Path, dest: &Path) -> io::Result<()> {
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
fn rename_new(source: &Path, dest: &Path) -> io::Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_replace_applies_to_copy_and_rename() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("file");
        let dest = dir.path().join("copy");
        fs::write(&source, "first").unwrap();
        execute(Transfer::Copy, &source, &dest).unwrap();
        fs::write(&source, "second").unwrap();
        for action in [Transfer::Copy, Transfer::Move] {
            assert!(execute(action, &source, &dest).is_err());
            assert_eq!(fs::read(&source).unwrap(), b"second");
            assert_eq!(fs::read(&dest).unwrap(), b"first");
        }
    }

    #[test]
    fn cross_device_fallback_handles_nested_and_empty_folders() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("moved");
        fs::create_dir_all(source.join("empty")).unwrap();
        fs::write(source.join("file"), "data").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("file", source.join("link")).unwrap();
        staged_copy(Transfer::Move, &source, &dest).unwrap();
        assert!(!source.exists());
        assert_eq!(fs::read(dest.join("file")).unwrap(), b"data");
        assert!(dest.join("empty").is_dir());
        #[cfg(unix)]
        assert_eq!(fs::read_link(dest.join("link")).unwrap(), Path::new("file"));
    }

    #[test]
    fn changed_source_survives_move_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original");
        let mut originals = Some(Vec::new());
        fs::write(&source, "before").unwrap();
        copy_tree(&source, &dir.path().join("copy"), &mut originals).unwrap();
        fs::write(&source, "changed").unwrap();
        assert!(
            originals
                .unwrap()
                .pop()
                .unwrap()
                .remove_if_unchanged()
                .is_err()
        );
        assert_eq!(fs::read(source).unwrap(), b"changed");
    }
}
