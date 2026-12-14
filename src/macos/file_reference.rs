use std::{
    fs::{self, Metadata},
    io::ErrorKind,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, UNIX_EPOCH},
};

use objc2::AnyThread;
use objc2_foundation::{
    NSData, NSDataBase64DecodingOptions, NSDataBase64EncodingOptions, NSFileNoSuchFileError,
    NSFileReadNoSuchFileError, NSString, NSURL, NSURLBookmarkCreationOptions as Create,
    NSURLBookmarkResolutionOptions as Resolve,
};
use serde::{Deserialize, Serialize, Serializer};

enum Failure {
    Missing,
    Unavailable,
}

#[derive(Debug, Serialize, Deserialize)]
struct Bookmark {
    inode: u64,
    device: u64,
    created: Option<Duration>,
    data: String,
    file_url: Option<String>,
}

// A scan and a quick close can race. Both share the same identity and bookmark.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(from = "Option<Bookmark>")]
pub struct Reference(Arc<OnceLock<Option<Bookmark>>>);

impl From<Option<Bookmark>> for Reference {
    fn from(value: Option<Bookmark>) -> Self {
        if value.is_none() {
            Self::default()
        } else {
            Self(Arc::new(OnceLock::from(value)))
        }
    }
}

impl Serialize for Reference {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.get().serialize(serializer)
    }
}

impl Reference {
    fn get(&self) -> Option<&Bookmark> {
        self.0.get().and_then(Option::as_ref)
    }

    pub fn identity(&self) -> Option<crate::identity::Identity> {
        let b = self.get()?;
        Some(crate::identity::Identity::from_bookmark(
            b.device, b.inode, b.created,
        ))
    }

    pub fn remember(&self, path: &Path) {
        if self.0.get().is_none()
            && let Ok(meta) = fs::symlink_metadata(path)
        {
            self.0.get_or_init(|| Bookmark::new(path, &meta));
        }
    }

    // Update the path only after the candidate matches the original file identity.
    fn refresh(&self, path: &mut PathBuf) -> Result<Metadata, Failure> {
        match fs::symlink_metadata(&*path) {
            Ok(meta) => {
                let bookmark = self.0.get_or_init(|| Bookmark::new(path, &meta));
                if bookmark.as_ref().is_some_and(|b| b.matches(&meta)) {
                    return Ok(meta);
                }
            }
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(Failure::Unavailable),
            _ => {}
        }
        let bookmark = self.get().ok_or(Failure::Unavailable)?;
        if let Some(moved) = bookmark.by_id()
            && let Ok(meta) = fs::symlink_metadata(&moved)
            && bookmark.matches(&meta)
        {
            *path = moved;
            return Ok(meta);
        }
        let moved = bookmark.resolve()?;
        let meta = fs::symlink_metadata(&moved).map_err(|err| match err.kind() {
            ErrorKind::NotFound => Failure::Missing,
            _ => Failure::Unavailable,
        })?;
        if !bookmark.matches(&meta) {
            return Err(Failure::Missing);
        }
        *path = moved;
        Ok(meta)
    }

    pub fn scan(&self, mut path: PathBuf) -> Option<(PathBuf, Metadata)> {
        let mut meta = self.refresh(&mut path).ok()?;
        if meta.is_symlink() {
            meta = fs::metadata(&path).ok()?;
        }
        Some((path, meta))
    }

    pub fn for_scan(self) -> Self {
        if self.get().is_none() {
            Self::default()
        } else {
            self
        }
    }

    // Only a confirmed loss on a mounted volume removes an item from a restored shelf.
    pub fn locate(&self, mut path: PathBuf) -> Option<PathBuf> {
        if !matches!(self.refresh(&mut path), Err(Failure::Missing)) {
            return Some(path);
        }
        let Some(bookmark) = self.get() else {
            return Some(path);
        };
        let online = path
            .ancestors()
            .skip(1)
            .find_map(|p| fs::metadata(p).ok())
            .is_some_and(|parent| parent.dev() == bookmark.device);
        (!online).then_some(path)
    }
}

impl Bookmark {
    fn new(path: &Path, meta: &Metadata) -> Option<Self> {
        let url = NSURL::from_file_path(path);
        let data = url.as_ref().and_then(|u| {
            u.bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
                Create::WithoutImplicitSecurityScope,
                None,
                None,
            )
            .ok()
        });
        Some(Self {
            inode: meta.ino(),
            device: meta.dev(),
            created: Self::created(meta),
            data: data
                .map(|d| {
                    d.base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty())
                        .to_string()
                })
                .unwrap_or_default(),
            file_url: url
                .and_then(|u| u.fileReferenceURL())
                .and_then(|u| u.absoluteString())
                .map(|s| s.to_string()),
        })
    }

    fn created(meta: &Metadata) -> Option<Duration> {
        meta.created().ok()?.duration_since(UNIX_EPOCH).ok()
    }

    fn matches(&self, meta: &Metadata) -> bool {
        self.device == meta.dev() && self.inode == meta.ino() && self.created == Self::created(meta)
    }

    // A path-based bookmark can resolve to a replacement at the old name.
    fn by_id(&self) -> Option<PathBuf> {
        let reference = NSURL::URLWithString(&NSString::from_str(self.file_url.as_ref()?))?;
        if !reference.isFileReferenceURL() {
            return None;
        }
        reference.filePathURL()?.to_file_path()
    }

    fn resolve(&self) -> Result<PathBuf, Failure> {
        let data = NSData::initWithBase64EncodedString_options(
            NSData::alloc(),
            &NSString::from_str(&self.data),
            NSDataBase64DecodingOptions::empty(),
        )
        .ok_or(Failure::Unavailable)?;
        // The stale flag is optional. We validate the resolved file identity separately.
        let resolved = unsafe {
            NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                &data,
                Resolve::WithoutUI | Resolve::WithoutMounting,
                None,
                std::ptr::null_mut(),
            )
        }
        .map_err(|error| {
            if error.domain().to_string() == "NSCocoaErrorDomain"
                && [NSFileNoSuchFileError, NSFileReadNoSuchFileError].contains(&error.code())
            {
                Failure::Missing
            } else {
                Failure::Unavailable
            }
        })?;
        resolved
            .isFileURL()
            .then(|| resolved.to_file_path())
            .flatten()
            .ok_or(Failure::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(path: &Path) -> Reference {
        let reference = Reference::default();
        reference.remember(path);
        assert!(reference.get().is_some());
        serde_json::from_slice(&serde_json::to_vec(&reference).unwrap()).unwrap()
    }

    #[test]
    fn replacement_never_takes_the_originals_place() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("same.txt");
        let moved = dir.path().join("renamed.txt");
        fs::write(&old, "original").unwrap();
        let reference = saved(&old);
        fs::rename(&old, &moved).unwrap();
        fs::write(&old, "replacement").unwrap();
        assert_eq!(
            reference.scan(old.clone()).unwrap().0,
            moved.canonicalize().unwrap()
        );
        assert_eq!(
            reference
                .locate(old.clone())
                .unwrap()
                .canonicalize()
                .unwrap(),
            moved.canonicalize().unwrap()
        );
        fs::remove_file(&moved).unwrap();
        assert!(reference.scan(old.clone()).is_none());
        assert_eq!(reference.locate(old), None);
    }

    #[test]
    fn persistent_bookmark_follows_a_move_without_a_file_reference_url() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("before");
        let new = dir.path().join("after");
        fs::write(&old, "fixture").unwrap();
        let mut data = serde_json::to_value(saved(&old)).unwrap();
        data["file_url"] = serde_json::Value::Null;
        let reference: Reference = serde_json::from_value(data).unwrap();
        fs::rename(&old, &new).unwrap();
        assert_eq!(
            reference.locate(old).unwrap().canonicalize().unwrap(),
            new.canonicalize().unwrap()
        );
    }

    #[test]
    fn unmounted_volume_and_unknown_identity_stay_recoverable() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        let mut saved = serde_json::to_value(saved(&path)).unwrap();
        saved["device"] = serde_json::json!(0);
        let offline: Reference = serde_json::from_value(saved).unwrap();
        drop(file);
        assert_eq!(offline.locate(path.clone()), Some(path.clone()));
        assert_eq!(Reference::default().locate(path.clone()), Some(path));
    }
}
