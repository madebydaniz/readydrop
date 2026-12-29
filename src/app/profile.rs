//! Ownership is held from preflight through the end of the GPUI event loop.
//! The schema is a commit point, independent of application and build versions.
use super::{FirstRun, PENDING, fresh_profile, latch_first_run, lock_instance};
use crate::{
    archive, flow,
    history::SavedShelf,
    settings::profile::{Appearance, SetupIssue, valid_id},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, ErrorKind, Seek, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

const SCHEMA: &str = "profile-schema.json";
const JOURNAL: &str = ".profile-migration.json";
const HISTORY: &str = "history.json";
const STORES: &[&str] = &["appearance.json", "archives.json", "flows.json", HISTORY];
type Stores = BTreeMap<String, Vec<u8>>;
type Step = fn(&mut Stores) -> io::Result<()>;
const STEPS: &[Step] = &[adopt];

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

fn bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => fs::read(path).map(Some),
        Ok(_) => Err(invalid()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn schema(dir: &Path, steps: &[Step]) -> io::Result<usize> {
    let Some(data) = bytes(&dir.join(SCHEMA))? else {
        return Ok(0);
    };
    let value = serde_json::from_slice::<u64>(&data)?;
    if value > steps.len() as u64 {
        return Err(ErrorKind::Unsupported.into());
    }
    Ok(value as usize)
}

fn validate(stores: &Stores) -> io::Result<()> {
    for (name, data) in stores {
        match name.as_str() {
            "appearance.json" => {
                serde_json::from_slice::<Appearance>(data)?;
            }
            "archives.json" => {
                serde_json::from_slice::<archive::Options>(data)?;
            }
            "flows.json" if flow::valid_store(data) => (),
            HISTORY => {
                let rows = serde_json::from_slice::<Vec<SavedShelf>>(data)?;
                if rows.iter().any(|r| !r.valid_record()) {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
    Ok(())
}

fn read_stores(dir: &Path) -> io::Result<Stores> {
    if let Some(raw) = bytes(&dir.join("installation-id"))?
        && !std::str::from_utf8(&raw).is_ok_and(|s| valid_id(s.trim()))
    {
        return Err(invalid());
    }
    for folder in ["OCR", "OCR/models-v1", "Content", "Content/v1", "Results"] {
        match fs::symlink_metadata(dir.join(folder)) {
            Ok(m) if m.is_dir() => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            _ => return Err(invalid()),
        }
    }
    if let Some(data) = bytes(&dir.join("OCR/models-v1/removed.json"))? {
        serde_json::from_slice::<BTreeSet<String>>(&data)?;
    }
    // A damaged onboarding marker has its own explicit, backup-first recovery UI.
    if matches!(FirstRun::read(dir), Err(SetupIssue::Unsupported)) {
        return Err(ErrorKind::Unsupported.into());
    }
    let mut stores = Stores::new();
    for &name in STORES {
        if let Some(data) = bytes(&dir.join(name))? {
            stores.insert(name.into(), data);
        }
    }
    Ok(stores)
}

fn inspect(dir: &Path) -> io::Result<Stores> {
    let stores = read_stores(dir)?;
    if let Err(error) = validate(&stores) {
        if let Some(raw) = stores.get(HISTORY)
            && recovery_rows(raw).is_ok()
        {
            let hash = digest(raw);
            let mut other = stores;
            other.remove(HISTORY);
            validate(&other)?;
            return Err(io::Error::new(ErrorKind::InvalidData, MixedHistory(hash)));
        }
        return Err(error);
    }
    Ok(stores)
}

fn adopt(stores: &mut Stores) -> io::Result<()> {
    let Some(raw) = stores.get_mut(HISTORY) else {
        return Ok(());
    };
    // Patch the raw objects, keeping extension fields and all existing IDs.
    let mut rows: Vec<serde_json::Value> = serde_json::from_slice(raw)?;
    let mut changed = false;
    for row in &mut rows {
        if row.get("id").is_none() {
            row["id"] = Uuid::new_v4().to_string().into();
            changed = true;
        }
        if row.get("folders").is_none() {
            row["folders"] = serde_json::json!([]);
            changed = true;
        }
    }
    if changed {
        *raw = serde_json::to_vec(&rows)?;
    }
    Ok(())
}

fn digest(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for b in Sha256::digest(data) {
        write!(hex, "{b:02x}").unwrap();
    }
    hex
}

fn put(dir: &Path, name: &str, data: &[u8], replace: bool) -> io::Result<()> {
    let file = dir.join(name);
    let mut staged = NamedTempFile::new_in(dir)?;
    staged.write_all(data)?;
    staged.as_file().sync_all()?;
    if replace {
        staged.persist(&file)?;
    } else {
        staged.persist_noclobber(&file)?;
    }
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    if bytes(&file)?.as_deref() != Some(data) {
        return Err(invalid());
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Change {
    name: String,
    old: String,
    new: String,
}

impl Change {
    fn backup(&self) -> String {
        format!(".migration-{}-{}.bak", self.name, self.old)
    }
}

#[derive(Serialize, Deserialize)]
struct Journal {
    from: usize,
    to: usize,
    changes: Vec<Change>,
}

fn recover(dir: &Path, version: usize, latest: usize) -> io::Result<()> {
    let Some(raw) = bytes(&dir.join(JOURNAL))? else {
        return Ok(());
    };
    let log: Journal = serde_json::from_slice(&raw)?;
    if log.to > latest || log.from >= log.to || (version != log.from && version != log.to) {
        return Err(invalid());
    }
    let mut restore = Vec::new();
    let mut seen = BTreeSet::new();
    for c in log.changes {
        if !seen.insert(c.name.clone())
            || !STORES.contains(&c.name.as_str())
            || c.old.len() != 64
            || !c.old.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid());
        }
        let current = digest(&bytes(&dir.join(&c.name))?.ok_or_else(invalid)?);
        if current == c.new {
            if version == log.from {
                let original = bytes(&dir.join(c.backup()))?.ok_or_else(invalid)?;
                if digest(&original) != c.old {
                    return Err(invalid());
                }
                restore.push((c.name, original));
            }
        } else if current != c.old || version != log.from {
            return Err(invalid());
        }
    }
    for (name, data) in restore {
        put(dir, &name, &data, true)?;
    }
    clear_journal(dir)
}

fn clear_journal(dir: &Path) -> io::Result<()> {
    fs::remove_file(dir.join(JOURNAL))?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn migrate(
    dir: &Path,
    steps: &[Step],
    mut checkpoint: impl FnMut(&str) -> io::Result<()>,
) -> io::Result<()> {
    let from = schema(dir, steps)?;
    let to = steps.len();
    recover(dir, from, to)?;
    let original = inspect(dir)?;
    if from == to {
        return Ok(());
    }
    let mut next = original.clone();
    for step in &steps[from..] {
        step(&mut next)?;
        validate(&next)?;
    }
    if !original.keys().eq(next.keys()) {
        return Err(invalid());
    }
    let mut log = Journal {
        from,
        to,
        changes: vec![],
    };
    for (name, data) in &next {
        let old = &original[name];
        if data == old {
            continue;
        }
        if fs::metadata(dir.join(name))?.permissions().readonly() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let change = Change {
            name: name.clone(),
            old: digest(old),
            new: digest(data),
        };
        let backup = change.backup();
        checkpoint("backup")?;
        match bytes(&dir.join(&backup))? {
            Some(saved) if saved == *old => (),
            Some(_) => return Err(invalid()),
            None => put(dir, &backup, old, false)?,
        }
        log.changes.push(change);
    }
    if !log.changes.is_empty() {
        put(dir, JOURNAL, &serde_json::to_vec(&log)?, false)?;
        checkpoint(JOURNAL)?;
        for change in &log.changes {
            let name = &change.name;
            if bytes(&dir.join(name))?.as_ref() != Some(&original[name]) {
                return Err(invalid());
            }
            put(dir, name, &next[name], true)?;
            checkpoint(name)?;
        }
    }
    if !log.changes.is_empty() && inspect(dir)? != next {
        return Err(invalid());
    }
    if schema(dir, steps)? != from {
        return Err(invalid());
    }
    checkpoint("commit")?;
    put(
        dir,
        SCHEMA,
        &serde_json::to_vec(&to)?,
        dir.join(SCHEMA).try_exists()?,
    )?;
    checkpoint(SCHEMA)?;
    if !log.changes.is_empty() {
        clear_journal(dir)?;
    }
    Ok(())
}

pub(crate) fn check_version(dir: &Path) -> io::Result<()> {
    schema(dir, STEPS).map(|_| ())
}
pub(crate) fn acquire(dir: &Path) -> io::Result<Option<(File, bool, bool)>> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() => (),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        _ => return Err(invalid()),
    }
    let fresh = fresh_profile(dir);
    // Even creation of a lock must leave a newer profile untouched.
    check_version(dir)?;
    let Some(mut lock) = lock_instance(dir)? else {
        return Ok(None);
    };
    if fresh && lock.metadata()?.len() == 0 && !dir.join(SCHEMA).try_exists()? {
        lock.write_all(PENDING)?;
        lock.sync_all()?;
        lock.rewind()?;
    }
    migrate(dir, STEPS, |_| Ok(()))?;
    let failed = latch_first_run(dir, false, &lock).is_err();
    Ok(Some((lock, fresh, failed)))
}

#[derive(Debug, Clone)]
struct MixedHistory(String);

impl std::fmt::Display for MixedHistory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("history contains recoverable shelves")
    }
}
impl std::error::Error for MixedHistory {}

fn recovery_rows(raw: &[u8]) -> io::Result<Vec<serde_json::Value>> {
    let mut rows: Vec<serde_json::Value> = serde_json::from_slice(raw)?;
    let count = rows.len();
    rows.retain(|row| {
        serde_json::from_value::<SavedShelf>(row.clone()).is_ok_and(|s| s.valid_record())
    });
    if rows.is_empty() || count == rows.len() {
        return Err(invalid());
    }
    Ok(rows)
}

impl MixedHistory {
    fn offer(error: &io::Error) -> Option<Self> {
        error.get_ref()?.downcast_ref::<Self>().cloned()
    }
    fn restore(&self, dir: &Path) -> io::Result<()> {
        if !fs::symlink_metadata(dir)?.is_dir() {
            return Err(invalid());
        }
        let _lock = lock_instance(dir)?.ok_or_else(invalid)?;
        check_version(dir)?;
        if bytes(&dir.join(JOURNAL))?.is_some() {
            return Err(invalid());
        }
        let mut stores = read_stores(dir)?;
        let raw = stores.remove(HISTORY).ok_or_else(invalid)?;
        if digest(&raw) != self.0 {
            return Err(invalid());
        }
        let repaired = serde_json::to_vec(&recovery_rows(&raw)?)?;
        stores.insert(HISTORY.to_owned(), repaired.clone());
        validate(&stores)?;
        let file = dir.join(HISTORY);
        if fs::metadata(&file)?.permissions().readonly() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let backup = format!("history-{}.backup.json", self.0);
        match bytes(&dir.join(&backup))? {
            None => put(dir, &backup, &raw, false)?,
            Some(copy) if copy == raw => (),
            _ => return Err(invalid()),
        }
        check_version(dir)?;
        crate::profile_store::Snapshot::from_bytes(&raw).replace(&file, &repaired)
    }
    fn response(&self, dir: &Path) -> String {
        crate::i18n::tr(if self.restore(dir).is_ok() {
            "profile-recovered"
        } else {
            "profile-recovery-failed"
        })
    }
}

pub(super) fn explain(dir: &Path, error: &io::Error) {
    use crate::i18n::{set_language, tr};
    set_language("");
    let offer = MixedHistory::offer(error);
    let detail = match error.kind() {
        _ if offer.is_some() => tr("profile-recover-detail"),
        ErrorKind::Unsupported => tr("profile-too-new"),
        ErrorKind::InvalidData | ErrorKind::UnexpectedEof => tr("profile-damaged"),
        _ => tr("setup-state"),
    };
    #[cfg(target_os = "macos")]
    if let Some(offer) = offer {
        if crate::macos::activation::confirm_recovery(&detail) {
            crate::macos::activation::show_alert("app-data", &offer.response(dir));
        }
    } else {
        crate::macos::activation::show_alert("app-data", &detail);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use gpui::{AppContext, prelude::*};
        struct Blocked;
        impl gpui::Render for Blocked {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                gpui::div()
            }
        }
        let dir = dir.to_owned();
        let app = gpui::Application::with_platform(gpui_platform::current_platform(false));
        app.run(move |cx| {
            cx.open_window(gpui::WindowOptions::default(), move |w, cx| {
                w.set_window_title("ReadyDrop");
                let buttons = if offer.is_some() {
                    vec![tr("cancel"), tr("profile-recover")]
                } else {
                    vec![tr("ok")]
                };
                let handle = w.window_handle();
                let answer = crate::ui::components::prompt::ask(
                    w,
                    gpui::PromptLevel::Warning,
                    &tr("app-data"),
                    Some(&detail),
                    &buttons.iter().map(String::as_str).collect::<Vec<_>>(),
                    cx,
                );
                cx.spawn(async move |cx| {
                    if matches!(answer.await, Ok(1))
                        && let Some(offer) = offer
                    {
                        let message = offer.response(&dir);
                        if let Ok(result) = cx.update(|cx| {
                            cx.update_window(handle, |_, w, cx| {
                                crate::ui::components::prompt::ask(
                                    w,
                                    gpui::PromptLevel::Info,
                                    &tr("app-data"),
                                    Some(&message),
                                    &[tr("ok").as_str()],
                                    cx,
                                )
                            })
                        }) {
                            let _ = result.await;
                        }
                    }
                    cx.update(|cx| cx.quit());
                })
                .detach();
                cx.new(|_| Blocked)
            })
            .detach_and_log_err(cx);
        });
    }
}

#[cfg(test)]
mod tests;
