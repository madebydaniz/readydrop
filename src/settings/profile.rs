use crate::profile_store::Snapshot;
use crate::ui::theme::Theme;
use gpui::App;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub(crate) struct Appearance {
    pub theme: Theme,
    pub check_updates: bool,
    #[cfg(not(target_os = "macos"))]
    pub language: String,
    #[cfg(not(target_os = "macos"))]
    pub sort: crate::Sort,
    #[cfg(target_os = "linux")]
    pub file_click: super::click::FileClick,
    #[cfg(target_os = "linux")]
    pub border_click: super::click::BorderClick,
    #[cfg(target_os = "linux")]
    pub move_aside: bool,
}

pub(crate) struct Profile {
    pub dir: PathBuf,
    pub id: Option<String>,
    pub options: Appearance,
    pub error: bool,
    unreadable: bool,
    snapshot: Snapshot,
}
impl gpui::Global for Profile {}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum FirstRun {
    Welcome,
    Languages,
    InProgress(crate::onboarding::Progress),
    Completed,
    Skipped,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SetupIssue {
    Access,
    Unsupported,
    Corrupt(Vec<u8>),
    Backup,
}

impl FirstRun {
    const FILE: &'static str = "first-run-v1.json";

    pub fn resume(dir: &Path) -> Option<Self> {
        Self::read(dir).ok().flatten()
    }

    pub(crate) fn read(dir: &Path) -> Result<Option<Self>, SetupIssue> {
        let path = dir.join(Self::FILE);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Ok(m) if m.is_file() => {}
            _ => return Err(SetupIssue::Access),
        }
        let bytes = fs::read(path).map_err(|_| SetupIssue::Access)?;
        match serde_json::from_slice::<Self>(&bytes) {
            Ok(Self::InProgress(p)) if !p.valid() => Err(SetupIssue::Unsupported),
            Ok(value) => Ok(Some(value)),
            // A well-formed newer schema must never be treated as corrupt.
            Err(_) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                Err(e) if e.is_syntax() || e.is_eof() => Err(SetupIssue::Corrupt(bytes)),
                _ => Err(SetupIssue::Unsupported),
            },
        }
    }

    pub(crate) fn restart(dir: &Path, damaged: &[u8]) -> Result<(), SetupIssue> {
        let backup = dir.join(format!("first-run-v1.{}.bak", Uuid::new_v4()));
        Self::restart_at(dir, damaged, &backup)
    }

    fn restart_at(dir: &Path, damaged: &[u8], backup: &Path) -> Result<(), SetupIssue> {
        let unchanged =
            || matches!(Self::read(dir),Err(SetupIssue::Corrupt(bytes)) if bytes==damaged);
        if !unchanged() {
            return Err(SetupIssue::Access);
        }
        let mut copy = NamedTempFile::new_in(dir).map_err(|_| SetupIssue::Backup)?;
        copy.write_all(damaged)
            .and_then(|_| copy.as_file().sync_all())
            .map_err(|_| SetupIssue::Backup)?;
        copy.persist_noclobber(backup)
            .map_err(|_| SetupIssue::Backup)?;
        let marker = Self::Welcome.stage(dir).map_err(|_| SetupIssue::Access)?;
        if !unchanged() {
            return Err(SetupIssue::Access);
        }
        marker
            .persist(dir.join(Self::FILE))
            .map_err(|_| SetupIssue::Access)?;
        Ok(())
    }

    pub(crate) fn persist(self, dir: &Path) -> io::Result<()> {
        if let Some(old @ (Self::Skipped | Self::Completed)) =
            Self::read(dir).map_err(|_| io::ErrorKind::InvalidData)?
        {
            return if self == old {
                Ok(())
            } else {
                Err(io::ErrorKind::AlreadyExists.into())
            };
        }
        self.stage(dir)?.persist(dir.join(Self::FILE))?;
        Ok(())
    }
    fn stage(self, dir: &Path) -> io::Result<NamedTempFile> {
        let mut tmp = NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, &self)?;
        tmp.as_file().sync_all()?;
        Ok(tmp)
    }

    pub fn record(self, cx: &mut App) -> bool {
        cx.try_global::<Profile>()
            .is_some_and(|p| self.persist(&p.dir).is_ok())
    }
}

const ID_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn short_id(seed: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(seed.to_ascii_lowercase())[..10]
        .iter()
        .map(|&byte| ID_ALPHABET[usize::from(byte & 31)] as char)
        .collect()
}

pub(crate) fn valid_id(id: &str) -> bool {
    (id.len() == 10 && id.bytes().all(|b| ID_ALPHABET.contains(&b)))
        || (id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        || (id.len() == 36 && Uuid::parse_str(id).is_ok_and(|v| !v.is_nil()))
}
fn identity(dir: &Path, legacy: Option<String>) -> io::Result<String> {
    let file = dir.join("installation-id");
    match fs::read_to_string(&file) {
        Ok(id) if valid_id(id.trim()) => return Ok(id.trim().to_owned()),
        Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let id = legacy
        .filter(|v| valid_id(v))
        .unwrap_or_else(|| short_id(&Uuid::new_v4().to_string()));
    let mut tmp = NamedTempFile::new_in(dir)?;
    writeln!(tmp, "{id}")?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(file)?;
    Ok(id)
}
impl Profile {
    fn open(dir: &Path, legacy: Option<String>) -> Self {
        let options = match fs::read(dir.join("appearance.json")) {
            Ok(raw) => Snapshot::read(&raw, |b| serde_json::from_slice(b).ok()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Some((Snapshot::default(), Appearance::default()))
            }
            Err(_) => None,
        };
        // Keep pre-release profile files intact during upgrades.
        let id = identity(dir, legacy).ok().map(|value| {
            if value.len() == 10 {
                value
            } else {
                short_id(&value)
            }
        });
        let unreadable = options.is_none();
        let (snapshot, options) = options.unwrap_or_default();
        Self {
            dir: dir.into(),
            id,
            error: unreadable,
            unreadable,
            snapshot,
            options,
        }
    }
    fn save(&mut self, options: Appearance) -> io::Result<()> {
        if self.unreadable {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.snapshot
            .save(&self.dir.join("appearance.json"), &options)?;
        self.options = options;
        Ok(())
    }
    pub fn edit(cx: &mut App, change: impl FnOnce(&mut Appearance)) {
        let Some(profile) = cx.try_global::<Self>() else {
            return;
        };
        let mut options = profile.options.clone();
        let before = options.clone();
        change(&mut options);
        let profile = cx.global_mut::<Self>();
        profile.error = profile.save(options).is_err();
        let options = profile.options.clone();
        if before.theme != options.theme {
            options.theme.apply(cx);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let language = before.language != options.language;
            if language {
                crate::i18n::set_language(&options.language);
                crate::app::recovery::refresh_language(cx);
            }
            if language || before.sort != options.sort {
                for h in cx
                    .windows()
                    .into_iter()
                    .filter_map(|h| h.downcast::<crate::ShelfWindow>())
                {
                    let _ = h.update(cx, |v, w, cx| {
                        if before.sort != options.sort && !v.overrides.sort {
                            v.shelf.sort_by(options.sort);
                        }
                        if language && v.settings.name.is_empty() {
                            v.refresh_title(w, cx);
                        }
                        cx.notify();
                    });
                }
            }
        }
        cx.refresh_windows()
    }
    pub fn id(cx: &App) -> String {
        cx.try_global::<Self>()
            .and_then(|p| p.id.clone())
            .unwrap_or_default()
    }
}
pub(crate) fn install(dir: &Path, locale: &str, cx: &mut App) {
    let existing = [
        "history.json",
        "archives.json",
        "flows.json",
        "installation-id",
    ]
    .iter()
    .any(|name| dir.join(name).exists());
    #[cfg(target_os = "macos")]
    let legacy = crate::macos::bundle::legacy_id(existing);
    #[cfg(not(target_os = "macos"))]
    let legacy = None;
    let profile = Profile::open(dir, legacy);
    #[cfg(not(target_os = "macos"))]
    crate::i18n::set_language(&profile.options.language);
    profile.options.theme.apply(cx);
    cx.set_global(profile);
    crate::flow::ui::install(cx, dir.join("flows.json"));
    crate::flow::ui::install_models(cx, dir, !existing, locale);
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Overrides {
    pub color: bool,
    pub space: bool,
    pub sort: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_id_lives_outside_reset_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Profile::open(dir.path(), None);
        let id = p.id.clone().unwrap();
        assert_eq!(id.len(), 10);
        assert!(
            id.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("installation-id"))
                .unwrap()
                .trim(),
            id
        );
        p.save(Appearance::default()).unwrap();
        fs::write(dir.path().join("history.json"), b"[]").unwrap();
        assert_eq!(
            Profile::open(dir.path(), Some("123456789ABC".into())).id,
            Some(id.clone())
        );
        let other = tempfile::tempdir().unwrap();
        assert_ne!(Profile::open(other.path(), None).id, Some(id));
        let old = tempfile::tempdir().unwrap();
        assert_eq!(
            identity(old.path(), Some("123456789ABC".into())).unwrap(),
            "123456789ABC"
        );
        assert_eq!(identity(old.path(), None).unwrap(), "123456789ABC");
        let code = Profile::open(old.path(), None).id.unwrap();
        assert_eq!(code.len(), 10);
        assert_eq!(Profile::open(old.path(), None).id, Some(code));
        fs::write(old.path().join("installation-id"), "invalid").unwrap();
        assert!(identity(old.path(), None).is_err());
        assert!(identity(&old.path().join("missing"), None).is_err());
    }
}

#[test]
fn setup_repair_preserves_unreadable_future_and_replaced_markers() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let path = dir.join(FirstRun::FILE);
    let broken = br#"{"InProgress":"#;
    fs::create_dir(&path).unwrap();
    assert_eq!(FirstRun::read(dir), Err(SetupIssue::Access));
    fs::remove_dir(&path).unwrap();
    fs::write(&path, broken).unwrap();
    assert_eq!(
        FirstRun::read(dir),
        Err(SetupIssue::Corrupt(broken.to_vec()))
    );
    let backup = dir.join("taken.bak");
    fs::write(&backup, b"earlier").unwrap();
    assert_eq!(
        FirstRun::restart_at(dir, broken, &backup),
        Err(SetupIssue::Backup)
    );
    assert_eq!(fs::read(&path).unwrap(), broken);
    assert_eq!(fs::read(backup).unwrap(), b"earlier");
    for future in [r#"{"version":2}"#, r#""NewStep""#] {
        fs::write(&path, future).unwrap();
        assert_eq!(FirstRun::read(dir), Err(SetupIssue::Unsupported));
        assert!(FirstRun::restart(dir, broken).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), future);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn legacy_shelf_gestures_default_safely_and_follow_the_profile() {
    use super::click::{BorderClick, FileClick};
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("appearance.json"),
        br#"{"language":"de","theme":"Dark"}"#,
    )
    .unwrap();
    let mut profile = Profile::open(d.path(), None);
    assert_eq!(profile.options.file_click, FileClick::Reveal);
    assert_eq!(profile.options.border_click, BorderClick::Edge);
    assert!(!profile.options.move_aside);
    let mut options = profile.options.clone();
    options.file_click = FileClick::None;
    options.border_click = BorderClick::Corner;
    options.move_aside = true;
    profile.save(options).unwrap();
    let after = Profile::open(d.path(), None).options;
    assert_eq!(after.file_click, FileClick::None);
    assert_eq!(after.border_click, BorderClick::Corner);
    assert!(after.move_aside);
    assert_eq!(after.language, "de");
    assert!(matches!(after.theme, Theme::Dark));
}
