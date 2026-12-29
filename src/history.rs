use crate::profile_store::Snapshot;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Settings, Sort, settings::COLORS};

const LIMIT: usize = 50;

pub(crate) fn history_date(seconds: u64) -> String {
    let Some(stamp) = i64::try_from(seconds)
        .ok()
        .and_then(|s| jiff::Timestamp::from_second(s).ok())
    else {
        return "—".into();
    };
    let now = jiff::Zoned::now();
    let local = stamp.to_zoned(now.time_zone().clone());
    if local.date() == now.date() {
        return format!(
            "{}, {}",
            crate::i18n::tr("history-today"),
            local.strftime("%H:%M")
        );
    }
    let pattern = match crate::i18n::locale() {
        "de" => "%d.%m.%y, %H:%M",
        "fa" => "%Y/%m/%d, %H:%M",
        _ => "%m/%d/%y, %H:%M",
    };
    local.strftime(pattern).to_string()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedShelf {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) open: bool,
    pub title: String,
    #[serde(default)]
    pub counted: bool,
    #[serde(with = "crate::path_serde")]
    pub paths: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<crate::identity::Reference>,
    #[serde(default)]
    pub folders: Vec<usize>,
    #[serde(default)]
    pub overrides: Option<crate::settings::profile::Overrides>,
    pub settings: Settings,
    #[serde(default)]
    pub archive: crate::archive::Overrides,
    #[serde(default, skip_serializing_if = "crate::flow::Defaults::empty")]
    pub media: crate::flow::Defaults,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<crate::archive::Retry>,
    pub sort: Sort,
    pub grid: bool,
    pub closed_at: u64,
}

impl SavedShelf {
    pub(crate) fn valid_record(&self) -> bool {
        (!self.paths.is_empty() || self.settings.pinned)
            && self.paths.iter().all(|p| p.is_absolute())
    }

    pub(crate) fn pin_subtitle(&self, format_date: impl FnOnce(u64) -> String) -> String {
        if self.open {
            crate::i18n::tr("pin-open")
        } else {
            format_date(self.closed_at)
        }
    }

    pub(crate) fn localize_count(&mut self) {
        if self.counted && self.settings.name.is_empty() {
            let key = if self.folders.is_empty() {
                "file-count"
            } else {
                "item-count"
            };
            self.title = crate::i18n::counted(key, self.paths.len());
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn locate_files(mut self) -> Self {
        let paths = std::mem::take(&mut self.paths);
        let folders: std::collections::HashSet<_> =
            std::mem::take(&mut self.folders).into_iter().collect();
        let mut seen = std::collections::HashSet::new();
        let mut references = std::mem::take(&mut self.references).into_iter();
        for (index, path) in paths.into_iter().enumerate() {
            let reference = references.next().unwrap_or_default();
            // Preserve a pin's offline references without discarding other resolved moves.
            let fallback = self.settings.pinned.then(|| path.clone());
            if let Some(path) = reference
                .locate(path)
                .or(fallback)
                .filter(|p| seen.insert(p.clone()))
            {
                if folders.contains(&index) {
                    self.folders.push(self.paths.len());
                }
                self.paths.push(path);
                self.references.push(reference.for_scan());
            } else if self.settings.name.is_empty() {
                self.counted = true;
            }
        }
        self.localize_count();
        self
    }
}
#[derive(Clone, Default)]
pub struct History {
    pub(crate) file: Option<PathBuf>,
    pub(crate) entries: Vec<Arc<SavedShelf>>,
    pub(crate) open: std::collections::BTreeMap<Uuid, Arc<SavedShelf>>,
    revision: u64,
    writes: Arc<Mutex<Writes>>,
}

#[derive(Default)]
struct Writes {
    latest: u64,
    damaged: Option<Vec<u8>>,
    snapshot: Snapshot,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SaveOutcome {
    Committed,
    Superseded,
}

impl History {
    pub(crate) fn has_changes(&self) -> bool {
        self.revision != 0
    }

    pub(crate) fn next_snapshot(&mut self) -> Self {
        self.revision += 1;
        self.clone()
    }

    pub(crate) fn checkpoint(&mut self, mut shelf: SavedShelf) -> Self {
        // A live pin and its closed bookmark share exactly one identity.
        self.entries
            .retain(|old| old.id != shelf.id || (!old.settings.pinned && !shelf.settings.pinned));
        shelf.open = true;
        self.open.insert(shelf.id, Arc::new(shelf));
        self.next_snapshot()
    }

    // A file can become unreadable between startup preflight and session install.
    // Only recover syntactically damaged data, never a newer or unfamiliar shape.
    pub(crate) fn recover(file: PathBuf) -> io::Result<Self> {
        if !fs::symlink_metadata(&file)?.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let data = fs::read(&file)?;
        if !serde_json::from_slice::<serde_json::Value>(&data)
            .is_err_and(|e| e.is_syntax() || e.is_eof())
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            file: Some(file),
            writes: Arc::new(Mutex::new(Writes {
                latest: 0,
                snapshot: Snapshot::from_bytes(&data),
                damaged: Some(data),
            })),
            ..Self::default()
        })
    }

    fn backup(file: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
        let backup = file.with_file_name(format!("history-{}.backup.json", Uuid::new_v4()));
        let mut temp =
            tempfile::NamedTempFile::new_in(file.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        temp.write_all(bytes)?;
        temp.as_file_mut().sync_all()?;
        temp.persist_noclobber(&backup)?;
        if fs::read(backup)? != bytes || fs::read(file)? != bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    pub(crate) fn load(file: PathBuf) -> io::Result<Self> {
        let mut history = Self {
            file: Some(file.clone()),
            ..Self::default()
        };
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(history),
            Err(err) => return Err(err),
        };
        let mut migrate = false;
        let rows = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes)?;

        let mut original = BTreeMap::new();
        let mut seen = std::collections::BTreeSet::new();
        for mut row in rows {
            migrate |= row.get("folders").is_none() || row.get("id").is_none();
            let mut entry: SavedShelf = serde_json::from_value(row.clone())?;
            if !entry.valid_record() {
                return Err(io::ErrorKind::InvalidData.into());
            }

            // A live window and its bookmark share an ID. Two live windows must not.
            while entry.id.is_nil() || !seen.insert((entry.id, entry.open)) {
                entry.id = Uuid::new_v4();
                migrate = true;
            }
            row["id"] = entry.id.to_string().into();
            if entry.open || !history.open.contains_key(&entry.id) {
                original.insert(entry.id, row);
            }
            if entry.settings.color >= COLORS.len() {
                entry.settings.color = 0;
            }
            if entry.settings.name.is_empty() {
                if let [path] = entry.paths.as_slice()
                    && path
                        .file_name()
                        .is_some_and(|name| name == entry.title.as_str())
                {
                    entry.counted = true;
                }
                entry.localize_count();
            }
            if entry.open {
                history.open.insert(entry.id, Arc::new(entry));
            } else {
                history.entries.push(Arc::new(entry));
            }
        }
        let total = history.entries.len();
        history
            .entries
            .retain(|entry| !history.open.contains_key(&entry.id));

        history.trim_recent();
        migrate |= total != history.entries.len();
        let mut snapshot = Snapshot::from_bytes(&bytes);
        let known = history
            .open
            .values()
            .chain(&history.entries)
            .collect::<Vec<_>>();
        snapshot.capture(
            serde_json::Value::Array(original.into_values().collect()),
            &known,
        )?;
        history.writes.lock().unwrap().snapshot = snapshot;
        if migrate {
            Self::backup(&file, &bytes)?;
            history.save()?;
        }
        Ok(history)
    }

    pub(crate) fn save(&self) -> io::Result<SaveOutcome> {
        let path = self.file.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        let rows: Vec<_> = self
            .open
            .values()
            .chain(
                self.entries
                    .iter()
                    .filter(|e| !self.open.contains_key(&e.id)),
            )
            .collect();
        for entry in &rows {
            for (reference, path) in entry.references.iter().zip(&entry.paths) {
                reference.remember(path);
            }
        }
        // Even a failed Clear fences older snapshots. The same revision can retry.
        let mut writes = self
            .writes
            .lock()
            .map_err(|_| io::Error::other("history lock"))?;
        if writes.latest > self.revision {
            return Ok(SaveOutcome::Superseded);
        }
        writes.latest = self.revision;
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        if let Some(bytes) = &writes.damaged {
            if rows.is_empty()
                || !fs::symlink_metadata(path)?.is_file()
                || fs::read(path)? != *bytes
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Self::backup(path, bytes)?;
        }
        // A retried Clear may recreate a missing store, but never replace a repair.
        if rows.is_empty() && !path.try_exists()? {
            let mut fresh = Snapshot::default();
            fresh.save(path, &rows)?;
            writes.snapshot = fresh;
        } else {
            writes.snapshot.save(path, &rows)?;
        }
        writes.damaged = None;
        Ok(SaveOutcome::Committed)
    }

    pub(crate) fn finish(&mut self, shelf: SavedShelf) {
        if shelf.paths.is_empty() && !shelf.settings.pinned {
            self.open.remove(&shelf.id);
            self.entries.retain(|old| old.id != shelf.id);
        } else {
            self.remember(shelf);
        }
    }

    fn remember(&mut self, shelf: SavedShelf) {
        self.open.remove(&shelf.id);
        self.entries.retain(|old| old.id != shelf.id);
        self.entries.insert(0, Arc::new(shelf));
        self.trim_recent();
    }

    fn trim_recent(&mut self) {
        let mut recent = 0;
        self.entries.retain(|entry| {
            recent += usize::from(!entry.settings.pinned);
            entry.settings.pinned || recent <= LIMIT
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_newer_save_cannot_acknowledge_an_older_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("blocked");
        fs::write(&parent, b"not a directory").unwrap();
        let older = History {
            file: Some(parent.join("history.json")),
            revision: 1,
            ..History::default()
        };
        let mut newer = older.clone();
        newer.revision += 1;

        assert!(newer.save().is_err());
        assert_eq!(older.save().unwrap(), SaveOutcome::Superseded);
        assert!(!parent.join("history.json").exists());
        fs::remove_file(&parent).unwrap();
        assert_eq!(newer.save().unwrap(), SaveOutcome::Committed);
        assert_eq!(fs::read(parent.join("history.json")).unwrap(), b"[]");
    }

    #[test]
    fn migration_backs_up_before_limiting_and_keeps_newest_valid_shelves() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.json");
        let mut rows = (0..55)
            .map(|i| {
                serde_json::json!({
                    "title": format!("Shelf {i}"), "paths": [dir.path().join(i.to_string())],
                    "settings": {}, "sort": "Added", "grid": false, "closed_at": 100 - i
                })
            })
            .collect::<Vec<_>>();
        rows.insert(1, serde_json::json!({"paths": false}));
        let damaged = serde_json::to_vec(&rows).unwrap();
        fs::write(&db, &damaged).unwrap();
        assert!(History::load(db.clone()).is_err());
        assert_eq!(fs::read(&db).unwrap(), damaged);
        rows.remove(1);
        let original = serde_json::to_vec(&rows).unwrap();
        fs::write(&db, &original).unwrap();
        let history = History::load(db.clone()).unwrap();
        assert_eq!(history.entries.len(), LIMIT);
        assert_eq!(history.entries[0].title, "Shelf 0");
        assert_eq!(history.entries[LIMIT - 1].title, "Shelf 49");
        let mut again = History::load(db.clone()).unwrap();
        assert_eq!(again.entries[0].id, history.entries[0].id);
        let backups = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p != &db)
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).unwrap(), original);
        let mut next = (*history.entries[0]).clone();
        next.id = Uuid::new_v4();
        again.remember(next);
        assert_eq!(again.entries.len(), LIMIT);
        assert_eq!(again.entries[LIMIT - 1].title, "Shelf 48");
        let stale = again.clone();
        again.entries.clear();
        again.revision += 1;
        assert_eq!(again.save().unwrap(), SaveOutcome::Committed);
        assert_eq!(stale.save().unwrap(), SaveOutcome::Superseded);
        assert!(History::load(db).unwrap().entries.is_empty());
    }
}

#[test]
fn unreadable_store_survives_startup_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    fs::write(&path, b"{truncated").unwrap();
    assert!(History::load(path.clone()).is_err());
    assert_eq!(fs::read(path).unwrap(), b"{truncated");
}

#[test]
fn damaged_session_never_saves_empty_or_over_a_repaired_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.json");
    fs::write(&path, b"[{").unwrap();
    let mut store = History::recover(path.clone()).unwrap();
    assert!(store.save().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"[{");
    let shelf = serde_json::json!({
        "title":"new", "paths":[dir.path().join("new")], "settings":{},
        "sort":"Added", "grid":false, "closed_at":10
    });
    store.remember(serde_json::from_value(shelf).unwrap());
    fs::write(&path, b"[]").unwrap();
    assert!(store.save().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"[]");
    assert!(History::recover(path).is_err());
}
