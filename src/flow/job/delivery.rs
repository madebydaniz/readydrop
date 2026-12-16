use super::*;
use std::fs::{File, Permissions};

const BESIDE: &str = "quick-write";
const LOCKED: &str = "quick-locked";

pub(super) fn stage(
    data: Vec<u8>,
    kind: Kind,
    dir: &Path,
    permissions: Option<Permissions>,
    error: &'static str,
) -> Result<(NamedTempFile, Stamp)> {
    let mut tmp = NamedTempFile::new_in(dir).map_err(|_| error)?;
    tmp.write_all(&data).map_err(|_| error)?;
    let hash: [u8; 32] = Sha256::digest(&data).into();
    drop(data);
    if let Some(mode) = permissions {
        tmp.as_file().set_permissions(mode).map_err(|_| error)?;
    }
    tmp.as_file().sync_all().map_err(|_| error)?;
    let (stamp, bytes) = Stamp::read(tmp.path(), None)?;
    if stamp.hash != hash || inspect(&bytes)? != kind {
        return Err(INVALID);
    }
    Ok((tmp, stamp))
}

pub(super) fn publish_new(
    mut tmp: NamedTempFile,
    requested: &Path,
    p: &Progress,
    error: &'static str,
) -> Result<PathBuf> {
    let mut path = requested.to_owned();
    loop {
        p.check()?;
        match tmp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                tmp = e.file;
                path = crate::transfer::available_name(requested, false).map_err(|_| error)?;
            }
            Err(_) => return Err(error),
        }
    }
}

impl Artifact {
    pub(super) fn resize(
        &self,
        data: Vec<u8>,
        kind: Kind,
        copy: bool,
        p: &Progress,
    ) -> Result<(PathBuf, Stamp)> {
        let path = &self.path;
        if !copy && self.kind == kind {
            self.stamp.checked(path)?;
            p.check()?;
            return Ok((path.clone(), self.stamp.clone()));
        }
        let dir = path.parent().ok_or(BESIDE)?;
        let permissions = if copy {
            None
        } else {
            let permissions = std::fs::symlink_metadata(path)
                .map_err(|_| READ)?
                .permissions();
            if permissions.readonly() {
                return Err(LOCKED);
            }
            Some(permissions)
        };
        let (tmp, stamp) = stage(data, kind, dir, permissions, BESIDE)?;
        let source = File::options()
            .read(true)
            .write(!copy)
            .open(path)
            .map_err(|_| LOCKED)?;
        if copy {
            source.try_lock_shared()
        } else {
            source.try_lock()
        }
        .map_err(|_| LOCKED)?;
        self.stamp.verify_locked(path, &source)?;
        let output = if copy {
            let mut name = path.file_stem().ok_or(INVALID)?.to_owned();
            name.push(" - Resized.");
            name.push(kind.ext());
            publish_new(tmp, &dir.join(name), p, BESIDE)?
        } else {
            // MoveFileEx cannot overwrite an open destination. Close our handle and
            // recheck the path, identity and content immediately before publication.
            #[cfg(windows)]
            {
                drop(source);
                self.stamp.checked(path)?;
            }
            p.check()?;
            tmp.persist(path).map_err(|_| BESIDE)?;
            path.clone()
        };
        Ok((output, stamp))
    }
}
