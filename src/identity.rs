#[cfg(target_os = "macos")]
pub use crate::macos::file_reference::Reference;

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::{
    fs::{self, Metadata},
    io,
    path::Path,
};

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    volume: u64,
    index: u64,
    created: Option<std::time::SystemTime>,
}

impl Identity {
    #[cfg(target_os = "macos")]
    pub fn from_bookmark(volume: u64, index: u64, created: Option<std::time::Duration>) -> Self {
        Self {
            volume,
            index,
            created: created.and_then(|t| std::time::UNIX_EPOCH.checked_add(t)),
        }
    }
    #[cfg(unix)]
    pub fn from_meta(meta: &Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self {
            volume: meta.dev(),
            index: meta.ino(),
            created: meta.created().ok(),
        }
    }

    pub fn at(path: &Path) -> io::Result<(Self, Metadata)> {
        let meta = fs::symlink_metadata(path)?;
        #[cfg(unix)]
        let id = Self::from_meta(&meta);
        #[cfg(windows)]
        let id = {
            use std::os::windows::fs::OpenOptionsExt;
            use windows::Win32::Storage::FileSystem::{
                FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            };
            let file = File::options()
                .access_mode(0)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
                .open(path)?;
            Self::of(&file)?
        };
        Ok((id, meta))
    }

    #[cfg(unix)]
    pub fn of(file: &File) -> io::Result<Self> {
        Ok(Self::from_meta(&file.metadata()?))
    }
    #[cfg(windows)]
    pub fn of(file: &File) -> io::Result<Self> {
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
        Ok(Self {
            volume: info.dwVolumeSerialNumber.into(),
            index,
            created: file.metadata()?.created().ok(),
        })
    }
}

#[cfg(not(target_os = "macos"))]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(from = "Option<Identity>")]
pub struct Reference(std::sync::Arc<std::sync::OnceLock<Identity>>);

#[cfg(not(target_os = "macos"))]
impl From<Option<Identity>> for Reference {
    fn from(id: Option<Identity>) -> Self {
        let reference = Self::default();
        if let Some(id) = id {
            let _ = reference.0.set(id);
        }
        reference
    }
}

#[cfg(not(target_os = "macos"))]
impl Serialize for Reference {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.get().serialize(serializer)
    }
}

#[cfg(not(target_os = "macos"))]
impl Reference {
    pub fn identity(&self) -> Option<Identity> {
        self.0.get().cloned()
    }

    pub fn remember(&self, path: &Path) {
        if self.0.get().is_none()
            && let Ok((id, _)) = Identity::at(path)
        {
            let _ = self.0.set(id);
        }
    }

    pub fn scan(&self, path: std::path::PathBuf) -> Option<(std::path::PathBuf, Metadata)> {
        let (id, mut meta) = Identity::at(&path).ok()?;
        if self.0.get_or_init(|| id.clone()) != &id {
            return None;
        }
        if meta.is_symlink() {
            meta = fs::metadata(&path).ok()?;
        }
        Some((path, meta))
    }
}

#[cfg(test)]
#[test]
fn restored_reference_rejects_a_replacement_at_the_original_path() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    fs::write(&a, "one").unwrap();
    let original = Reference::default();
    original.remember(&a);
    let bytes = serde_json::to_vec(&original).unwrap();
    let b = dir.path().join("b.txt");
    fs::rename(&a, &b).unwrap();
    fs::write(&a, "two").unwrap();
    let restored: Reference = serde_json::from_slice(&bytes).unwrap();
    if let Some((path, _)) = restored.scan(a) {
        assert_eq!(fs::read_to_string(path).unwrap(), "one");
    }
    assert!(restored.scan(b).is_some());
}
