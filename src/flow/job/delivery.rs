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
    write_staged(
        NamedTempFile::new_in(dir).map_err(|_| error)?,
        data,
        kind,
        permissions,
        error,
    )
}
pub(in crate::flow) fn write_staged(
    tmp: NamedTempFile,
    data: Vec<u8>,
    kind: Kind,
    permissions: Option<Permissions>,
    error: &'static str,
) -> Result<(NamedTempFile, Stamp)> {
    write_checked(tmp, data, permissions, error, |bytes| {
        Ok(match kind {
            Kind::Docx => word::validate(bytes)?,
            Kind::Text | Kind::Markdown => {
                std::str::from_utf8(bytes).is_ok_and(|s| !s.trim().is_empty() && !s.contains('\0'))
            }
            _ => inspect(bytes)? == kind,
        })
    })
}

pub(in crate::flow) fn write_checked(
    mut tmp: NamedTempFile,
    data: Vec<u8>,
    permissions: Option<Permissions>,
    error: &'static str,
    validate: impl FnOnce(&[u8]) -> Result<bool>,
) -> Result<(NamedTempFile, Stamp)> {
    tmp.write_all(&data).map_err(|_| error)?;
    let hash: [u8; 32] = Sha256::digest(&data).into();
    drop(data);
    if let Some(mode) = permissions {
        tmp.as_file().set_permissions(mode).map_err(|_| error)?;
    }
    tmp.as_file().sync_all().map_err(|_| error)?;
    let (stamp, bytes) = Stamp::read(tmp.path(), None)?;
    if stamp.hash != hash || !validate(&bytes)? {
        return Err(INVALID);
    }
    Ok((tmp, stamp))
}

pub(in crate::flow) fn publish_new(
    tmp: NamedTempFile,
    requested: &Path,
    check: impl Fn() -> Result<()>,
    error: &'static str,
) -> Result<PathBuf> {
    publish_new_avoiding(tmp, requested, check, error, |_| false)
}

pub(in crate::flow) fn publish_new_avoiding(
    mut tmp: NamedTempFile,
    requested: &Path,
    check: impl Fn() -> Result<()>,
    error: &'static str,
    reserved: impl Fn(&Path) -> bool,
) -> Result<PathBuf> {
    let next =
        || crate::transfer::available_name_avoiding(requested, false, &reserved).map_err(|_| error);
    let mut path = if reserved(requested) {
        next()?
    } else {
        requested.to_owned()
    };
    loop {
        check()?;
        match tmp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                tmp = e.file;
                path = next()?;
            }
            Err(_) => return Err(error),
        }
    }
}

impl Delivery {
    pub(in crate::flow) fn location<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<(&'a Path, &'static str)> {
        Ok(match self {
            Delivery::Results(dir) => {
                std::fs::create_dir_all(dir).map_err(|_| WRITE)?;
                (dir.as_path(), WRITE)
            }
            Delivery::Folder(dir) => (dir.as_path(), WRITE),
            Delivery::Beside => (path.parent().ok_or(BESIDE)?, BESIDE),
            Delivery::InPlace => (path.parent().ok_or(LOCKED)?, LOCKED),
        })
    }
}

impl Artifact {
    fn lock(&self, update: bool) -> Result<File> {
        let source = File::options()
            .read(true)
            .write(update)
            .open(&self.path)
            .map_err(|_| LOCKED)?;
        if update {
            source.try_lock()
        } else {
            source.try_lock_shared()
        }
        .map_err(|_| LOCKED)?;
        self.stamp.verify_locked(&self.path, &source)?;
        Ok(source)
    }
}

impl Run<'_> {
    pub(super) fn deliver(
        &self,
        destination: &Delivery,
        step: &Step,
        inputs: &[Input],
        out: &Item,
        data: Vec<u8>,
    ) -> Result<(PathBuf, Stamp)> {
        let first = &self.ready[&inputs[0]];
        let path = &first.path;
        let update = *destination == Delivery::InPlace;
        let (dir, error) = destination.location(path)?;
        let permissions = if update {
            if first.stamp.hash == <[u8; 32]>::from(Sha256::digest(&data)) {
                first.stamp.checked(path)?;
                self.progress.check()?;
                return Ok((path.clone(), first.stamp.clone()));
            }
            let permissions = std::fs::symlink_metadata(path)
                .map_err(|_| READ)?
                .permissions();
            if permissions.readonly() {
                return Err(LOCKED);
            }
            Some(permissions)
        } else {
            None
        };
        let (tmp, stamp) = stage(data, out.kind, dir, permissions, error)?;
        // Revalidate all sources after encoding, keeping locks until publication.
        let mut locks = Vec::with_capacity(inputs.len());
        for key in inputs {
            self.progress.check()?;
            locks.push(self.ready[key].lock(update)?);
        }
        let output = if update {
            #[cfg(windows)]
            {
                drop(locks);
                first.stamp.checked(path)?;
            }
            self.progress.check()?;
            tmp.persist(path).map_err(|_| error)?;
            path.clone()
        } else {
            let requested = if step.tool.combined() || matches!(step.tool, Word | Markdown) {
                dir.join(&out.name)
            } else {
                let mut name = path.file_stem().ok_or(INVALID)?.to_owned();
                name.push(format!(" - {}.{}", step.name, out.kind.ext()));
                dir.join(name)
            };
            publish_new_avoiding(
                tmp,
                &requested,
                || self.progress.check(),
                error,
                |name| self.previous.iter().any(|file| file.path == name),
            )?
        };
        Ok((output, stamp))
    }
}
