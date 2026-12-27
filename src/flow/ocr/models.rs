mod catalog;
mod languages;
use super::{binary, runtime};
pub(crate) use catalog::CATALOG;
pub(crate) use languages::Languages;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub(crate) struct Model {
    pub id: &'static str,
    pub locale: &'static str,
    pub name: &'static str,
    pub download: u64,
    pub bytes: u64,
    sha: &'static str,
}
impl Model {
    fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.traineddata", self.id))
    }
    fn valid(&self, dir: &Path) -> bool {
        let path = self.path(dir);
        fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == self.bytes)
            && crate::platform::resources::matches_digest(&path, self.sha, false)
    }
    pub fn bundled(&self) -> bool {
        matches!(self.id, "eng" | "deu" | "fas")
    }
    pub fn network_bytes(&self) -> u64 {
        if self.bundled() { 0 } else { self.download }
    }
    fn bundled_data(&self) -> io::Result<Vec<u8>> {
        let path = self.path(&super::resource_dir().map_err(io::Error::other)?);
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() != self.bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut data = Vec::with_capacity(self.bytes as usize);
        fs::File::open(path)?
            .take(self.bytes + 1)
            .read_to_end(&mut data)?;
        // Both seeding and explicit installs validate the digest in stage().
        Ok(data)
    }
    fn matches(&self, data: &[u8]) -> bool {
        data.len() as u64 == self.bytes
            && crate::platform::resources::matches_hash(&Sha256::digest(data), self.sha)
    }
    fn stage(&self, dir: &Path, data: &[u8]) -> io::Result<NamedTempFile> {
        if !self.matches(data) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut tmp = NamedTempFile::new_in(dir)?;
        tmp.write_all(data)?;
        tmp.as_file().sync_all()?;
        Ok(tmp)
    }
    fn write(&self, dir: &Path, data: &[u8]) -> io::Result<()> {
        self.stage(dir, data)?.persist(self.path(dir))?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Installed,
    Missing,
    Pending,
    Downloading(u64),
    Failed(&'static str),
}
#[derive(Default)]
struct Transfer {
    cancel: AtomicBool,
    received: AtomicU64,
}
type Id = &'static str;
#[derive(Default)]
struct State {
    checked: Option<Instant>,
    checking: bool,
    revision: u64,
    ready: Option<bool>,
    damaged: BTreeSet<Id>,
    installed: BTreeSet<Id>,
    disabled: BTreeSet<String>,
    users: HashMap<Id, usize>,
    errors: HashMap<Id, &'static str>,
    downloads: HashMap<Id, Arc<Transfer>>,
    // Keep at most one verified pack for an explicit storage retry.
    unsaved: Option<(Id, Vec<u8>)>,
}
#[derive(Clone)]
pub(crate) struct Manager {
    dir: PathBuf,
    state: Arc<Mutex<State>>,
    pub error: bool,
}
impl gpui::Global for Manager {}
impl Manager {
    pub fn open(profile: &Path) -> Self {
        let mut manager = Self {
            dir: profile.join("OCR").join("models-v1"),
            state: Default::default(),
            error: false,
        };
        manager.error = manager.restore().is_err();
        manager
    }
    pub fn engine(&self) -> bool {
        runtime().is_ok()
    }
    // Display snapshots never authorize a lease or starting a helper.
    pub fn readiness(&self, cx: &gpui::App) -> Option<bool> {
        let (ready, check) = self.request_check();
        if check {
            let manager = self.clone();
            let task = cx
                .background_executor()
                .spawn(async move { manager.refresh() });
            cx.spawn(async move |cx| {
                let retry = task.await;
                cx.update(|cx| cx.refresh_windows());
                if retry {
                    // Only a visible consumer schedules another check on redraw.
                    cx.background_executor().timer(Duration::from_secs(3)).await;
                    cx.update(|cx| cx.refresh_windows());
                }
            })
            .detach();
        }
        ready
    }

    fn request_check(&self) -> (Option<bool>, bool) {
        let mut s = self.state.lock().unwrap();
        let start = !s.checking
            && s.checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        s.checking |= start;
        (s.ready, start)
    }

    fn refresh(&self) -> bool {
        let (revision, installed) = {
            let s = self.state.lock().unwrap();
            (s.revision, s.installed.clone())
        };
        let ready = self.engine();
        let damaged = CATALOG
            .iter()
            .filter(|m| installed.contains(m.id) && !m.valid(&self.dir))
            .map(|m| m.id)
            .collect();
        let mut s = self.state.lock().unwrap();
        s.checking = false;
        if s.revision == revision {
            s.ready = Some(ready);
            s.checked = Some(Instant::now());
            s.damaged = damaged;
        }
        !ready || !s.damaged.is_empty()
    }

    pub fn invalidate(&self) {
        let mut s = self.state.lock().unwrap();
        s.checked = None;
        s.revision += 1;
    }

    fn save(&self, disabled: &BTreeSet<String>) -> io::Result<()> {
        let mut tmp = NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut tmp, disabled)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join("removed.json"))?;
        Ok(())
    }
    fn restore(&self) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let disabled = match fs::read(self.dir.join("removed.json")) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.save(&BTreeSet::new())?;
                BTreeSet::new()
            }
            Err(e) => return Err(e),
        };
        let mut s = State {
            disabled,
            ..State::default()
        };
        for model in CATALOG {
            if s.disabled.contains(model.id) {
                self.unlink(&mut s, model);
                continue;
            }
            if model.valid(&self.dir) {
                s.installed.insert(model.id);
            } else if model.bundled()
                && let Ok(data) = model.bundled_data()
            {
                match model.write(&self.dir, &data) {
                    Ok(()) => {
                        s.installed.insert(model.id);
                    }
                    Err(e) => {
                        s.errors.insert(
                            model.id,
                            if e.kind() == io::ErrorKind::InvalidData {
                                "model-invalid"
                            } else {
                                "model-storage"
                            },
                        );
                    }
                }
            }
        }
        *self.state.lock().unwrap() = s;
        Ok(())
    }
    pub fn removed(&self, id: Id) -> bool {
        self.state.lock().unwrap().disabled.contains(id)
    }
    pub fn status(&self, id: Id) -> Status {
        let status = self.display_status(id);
        if matches!(status, Status::Installed | Status::Failed("model-invalid"))
            && self.state.lock().unwrap().installed.contains(id)
        {
            if CATALOG.iter().any(|m| m.id == id && m.valid(&self.dir)) {
                Status::Installed
            } else {
                Status::Failed("model-invalid")
            }
        } else {
            status
        }
    }
    pub fn display_status(&self, id: Id) -> Status {
        let state = self.state.lock().unwrap();
        if let Some(task) = state.downloads.get(id).filter(|t| !t.cancel.load(Relaxed)) {
            Status::Downloading(task.received.load(Relaxed))
        } else if let Some(error) = state.errors.get(id) {
            Status::Failed(error)
        } else if state.installed.contains(id) {
            if state.disabled.contains(id) {
                Status::Pending
            } else if !state.damaged.contains(id) {
                Status::Installed
            } else {
                Status::Failed("model-invalid")
            }
        } else {
            Status::Missing
        }
    }
    pub fn installed(&self) -> impl Iterator<Item = &'static Model> + '_ {
        CATALOG
            .iter()
            .filter(|m| self.display_status(m.id) == Status::Installed)
    }
    pub fn acquire(
        &self,
        languages: impl IntoIterator<Item = Languages>,
    ) -> Result<Lease, &'static str> {
        let ids: BTreeSet<Id> = languages.into_iter().flat_map(Languages::ids).collect();
        if !ids.is_empty() && !self.engine() {
            self.invalidate();
            return Err(super::RUNTIME);
        }
        if ids.iter().any(|id| self.status(id) != Status::Installed) {
            self.invalidate();
            return Err("ocr-language-missing");
        }
        let mut state = self.state.lock().unwrap();
        if ids
            .iter()
            .any(|id| !state.installed.contains(id) || state.disabled.contains(*id))
        {
            return Err("ocr-language-missing");
        }
        for id in &ids {
            *state.users.entry(id).or_default() += 1;
        }
        Ok(Lease {
            manager: self.clone(),
            ids,
        })
    }
    pub fn remove(&self, model: &'static Model) -> io::Result<()> {
        let mut s = self.state.lock().unwrap();
        if self.error || s.downloads.contains_key(model.id) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let mut next = s.disabled.clone();
        next.insert(model.id.into());
        self.save(&next)?;
        s.disabled = next;
        if !s.users.contains_key(model.id) {
            self.unlink(&mut s, model);
        }
        Ok(())
    }
    fn unlink(&self, s: &mut State, m: &Model) {
        if let Err(e) = fs::remove_file(m.path(&self.dir))
            && e.kind() != io::ErrorKind::NotFound
        {
            s.errors.insert(m.id, "model-delete-failed");
            return;
        }
        s.revision += 1;
        s.checked = None;
        s.damaged.remove(m.id);
        s.installed.remove(m.id);
        s.errors.remove(m.id);
    }
    pub fn cancel(&self, id: Id) {
        if let Some(task) = self.state.lock().unwrap().downloads.get(id) {
            task.cancel.store(true, Relaxed)
        }
    }
    pub fn begin(&self, model: &'static Model) -> Option<Install> {
        let revision = self.state.lock().unwrap().revision;
        if self.status(model.id) == Status::Installed {
            return None;
        }
        let mut s = self.state.lock().unwrap();
        if self.error
            || (revision != s.revision && s.installed.contains(model.id))
            || s.users.contains_key(model.id)
            || s.downloads
                .get(model.id)
                .is_some_and(|t| !t.cancel.load(Relaxed))
        {
            return None;
        }
        let task = Arc::new(Transfer::default());
        s.errors.remove(model.id);
        s.revision += 1;
        s.checked = None;
        s.downloads.insert(model.id, task.clone());
        Some(Install {
            task,
            model,
            manager: self.clone(),
        })
    }
}

pub(crate) struct Lease {
    manager: Manager,
    ids: BTreeSet<Id>,
}
impl Lease {
    pub fn directory(&self) -> &Path {
        &self.manager.dir
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut s = self.manager.state.lock().unwrap();
        for m in CATALOG.iter().filter(|m| self.ids.contains(m.id)) {
            let count = s.users.get_mut(m.id).unwrap();
            *count -= 1;
            if *count == 0 {
                s.users.remove(m.id);
                if s.disabled.contains(m.id) {
                    self.manager.unlink(&mut s, m);
                }
            }
        }
    }
}

pub(crate) struct Install {
    manager: Manager,
    model: &'static Model,
    task: Arc<Transfer>,
}
pub(crate) struct Cancellation(Arc<Transfer>);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.cancel.store(true, Relaxed);
    }
}

impl Install {
    pub fn cancellation(&self) -> Cancellation {
        Cancellation(self.task.clone())
    }
    pub fn run(self) {
        let result = self.download();
        self.complete(result);
    }
    #[cfg(all(test, debug_assertions))]
    pub(crate) fn fail_storage(self) {
        self.complete(Err(io::ErrorKind::StorageFull.into()))
    }

    fn complete(self, result: io::Result<Vec<u8>>) {
        let m = self.model;
        let downloaded = result.is_ok();
        let staged = result.map(|data| (m.stage(&self.manager.dir, &data), data));
        let mut s = self.manager.state.lock().unwrap();
        if !s
            .downloads
            .get(m.id)
            .is_some_and(|active| Arc::ptr_eq(active, &self.task))
        {
            return;
        }
        s.downloads.remove(m.id);
        if self.task.cancel.load(Relaxed) {
            return;
        }
        let result = staged.and_then(|(file, data)| {
            if let Err(err) = file.and_then(|tmp| {
                tmp.persist(m.path(&self.manager.dir))
                    .map(|_| ())
                    .map_err(|e| e.error)
            }) {
                if err.kind() != io::ErrorKind::InvalidData {
                    s.unsaved = Some((m.id, data));
                }
                return Err(err);
            }
            if s.disabled.contains(m.id) {
                let mut next = s.disabled.clone();
                next.remove(m.id);
                if let Err(err) = self.manager.save(&next) {
                    self.manager.unlink(&mut s, m);
                    s.unsaved = Some((m.id, data));
                    return Err(err);
                }
                s.disabled = next;
            }
            s.revision += 1;
            s.checked = None;
            s.damaged.remove(m.id);
            s.installed.insert(m.id);
            Ok(())
        });
        if let Err(err) = result {
            s.errors.insert(
                m.id,
                match err.kind() {
                    io::ErrorKind::InvalidInput if m.bundled() => super::RUNTIME,
                    io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => "model-invalid",
                    io::ErrorKind::PermissionDenied
                    | io::ErrorKind::StorageFull
                    | io::ErrorKind::ReadOnlyFilesystem => "model-storage",
                    _ if downloaded => "model-storage",
                    _ => "model-network",
                },
            );
        }
    }
    fn download(&self) -> io::Result<Vec<u8>> {
        if self.task.cancel.load(Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        {
            let mut s = self.manager.state.lock().unwrap();
            if s.unsaved
                .as_ref()
                .is_some_and(|(id, _)| *id == self.model.id)
                && let Some((_, data)) = s.unsaved.take()
            {
                return Ok(data);
            }
        }
        if self.model.bundled() {
            return self
                .model
                .bundled_data()
                .map_err(|_| io::ErrorKind::InvalidInput.into());
        }
        let tmp = NamedTempFile::new_in(&self.manager.dir)?;
        let mut cmd = Command::new(runtime().map_err(io::Error::other)?.join(binary()));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .env_remove("NODE_V8_COVERAGE")
            .args([
                "--permission",
                "-e",
                include_str!("models/download.cjs"),
                "--",
                self.model.id,
            ])
            .arg(self.model.download.to_string())
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(tmp.as_file().try_clone()?)
            .spawn()?;
        let start = Instant::now();
        loop {
            let len = tmp
                .as_file()
                .metadata()
                .map(|m| m.len())
                .unwrap_or(u64::MAX);
            self.task
                .received
                .store(len.min(self.model.download), Relaxed);
            if self.task.cancel.load(Relaxed)
                || len > self.model.download
                || start.elapsed() > Duration::from_secs(100)
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::Interrupted.into());
            }
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(io::ErrorKind::ConnectionAborted.into());
                }
            }
        }
        if tmp.as_file().metadata()?.len() != self.model.download {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut data = Vec::new();
        flate2::read::GzDecoder::new(tmp.reopen()?)
            .take(self.model.bytes + 1)
            .read_to_end(&mut data)?;
        Ok(data)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_ids_and_locale() {
        for (locale, id) in [
            ("de-AT", "deu"),
            ("fa_IR", "fas"),
            ("en-US", "eng"),
            ("fr-FR", "fra"),
            ("xx", "eng"),
        ] {
            assert_eq!(Languages::preferred(locale).ids().collect::<Vec<_>>(), [id]);
        }
        let old: Languages = serde_json::from_str("[true,false,true]").unwrap();
        assert_eq!(serde_json::to_string(&old).unwrap(), r#"["eng","fas"]"#);
        let new: Languages = serde_json::from_str(r#"["fra","eng","deu"]"#).unwrap();
        assert_eq!(new.ids().collect::<Vec<_>>(), ["fra", "eng", "deu"]);
        assert!(serde_json::from_str::<Languages>(r#"["../bad"]"#).is_err());
    }
    #[test]
    fn removal_survives_restart_and_waits_for_last_worker() {
        if std::env::var_os("RD_OCR_TEST").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let m = Manager::open(dir.path());
        let en = Languages::preferred("en");
        let model = &CATALOG[0];
        let first = m.acquire([en]).unwrap();
        let second = m.acquire([en]).unwrap();
        m.remove(model).unwrap();
        assert!(matches!(m.status("eng"), Status::Pending));
        assert!(m.acquire([en]).is_err());
        drop(first);
        assert!(model.path(second.directory()).is_file());
        drop(second);
        assert!(!model.path(&m.dir).exists());
        for model in &CATALOG[1..3] {
            m.remove(model).unwrap()
        }
        let next = Manager::open(dir.path());
        assert_eq!(next.installed().count(), 0);
        let data = fs::read(model.path(&runtime().unwrap())).unwrap();
        let task = next.begin(model).unwrap();
        next.cancel("eng");
        task.complete(Ok(data.clone()));
        assert_eq!(next.status("eng"), Status::Missing);
        next.begin(model)
            .unwrap()
            .complete(Ok(data[..160].to_vec()));
        assert_eq!(next.status("eng"), Status::Failed("model-invalid"));
        assert!(!model.path(&m.dir).exists());
        let blocked = model.path(&m.dir);
        fs::create_dir(&blocked).unwrap();
        next.begin(model).unwrap().complete(Ok(data.clone()));
        assert!(blocked.is_dir());
        assert_eq!(next.status("eng"), Status::Failed("model-storage"));
        fs::remove_dir(blocked).unwrap();
        let retry = next.begin(model).unwrap();
        let recovered = retry.download().unwrap();
        assert_eq!(recovered, data);
        retry.complete(Ok(recovered));
        assert_eq!(Manager::open(dir.path()).installed().count(), 1);
    }
}

#[cfg(test)]
mod installation_errors {
    use super::*;
    #[test]
    fn display_checks_are_coalesced_but_never_authorize_execution() {
        let home = tempfile::tempdir().unwrap();
        let m = Manager::open(home.path());
        assert_eq!(m.request_check(), (None, true));
        assert_eq!(m.clone().request_check(), (None, false));
        m.refresh();
        assert_eq!(m.request_check(), (Some(true), false));
        let path = CATALOG[0].path(&m.dir);
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, b"broken").unwrap();
        assert_eq!(m.display_status("eng"), Status::Installed);
        assert!(m.acquire([Languages::preferred("en")]).is_err());
        assert!(m.request_check().1);
        assert!(m.refresh());
        assert_eq!(m.display_status("eng"), Status::Failed("model-invalid"));
        fs::write(path, bytes).unwrap();
        m.invalidate();
        assert!(m.request_check().1);
        assert!(!m.refresh());
        assert_eq!(m.display_status("eng"), Status::Installed);
        assert!(m.acquire([Languages::preferred("en")]).is_ok());
    }
    #[test]
    fn profile_damage_and_recovery_are_visible_without_restart() {
        let home = tempfile::tempdir().unwrap();
        let m = Manager::open(home.path());
        let file = CATALOG[0].path(&m.dir);
        let mut bytes = fs::read(&file).unwrap();
        let en = Languages::preferred("en");
        drop(m.acquire([en]).unwrap());
        bytes[0] ^= 1;
        fs::write(&file, &bytes).unwrap();
        assert_eq!(m.status("eng"), Status::Failed("model-invalid"));
        assert!(m.acquire([en]).is_err());
        bytes[0] ^= 1;
        m.begin(&CATALOG[0]).unwrap().complete(Ok(bytes));
        assert_eq!(m.status("eng"), Status::Installed);
        assert!(m.acquire([en]).is_ok());
    }
    #[test]
    fn offline_reinstall_preserves_opt_out_until_commit() {
        let home = tempfile::tempdir().unwrap();
        let m = Manager::open(home.path());
        for model in CATALOG.iter().filter(|l| l.bundled()) {
            m.remove(model).unwrap();
        }
        let m = Manager::open(home.path());
        let record = m.dir.join("removed.json");
        let before = fs::read(&record).unwrap();
        let en = &CATALOG[0];
        let cancelled = m.begin(en).unwrap();
        cancelled.cancellation().cancel();
        let install = m.begin(en).unwrap();
        cancelled.run();
        assert_eq!(m.status(en.id), Status::Downloading(0));
        let target = en.path(&m.dir);
        fs::create_dir(&target).unwrap();
        install.run();
        assert_eq!(m.status(en.id), Status::Failed("model-storage"));
        assert_eq!(fs::read(&record).unwrap(), before);
        fs::remove_dir(target).unwrap();
        m.begin(en).unwrap().run();
        assert_eq!(m.status("eng"), Status::Installed);
        assert!(m.removed("deu") && m.removed("fas"));
        let m = Manager::open(home.path());
        assert_eq!(m.installed().count(), 1);
        for id in ["deu", "fas"] {
            let model = CATALOG.iter().find(|l| l.id == id).unwrap();
            assert!(m.removed(id));
            m.begin(model).unwrap().run();
            assert!(model.valid(&m.dir));
        }
        let next = Manager::open(home.path());
        assert_eq!(next.installed().count(), 3);
        assert!(next.installed().all(|l| l.bundled() && !next.removed(l.id)));
        assert_eq!(next.status("fra"), Status::Missing);
    }

    #[test]
    fn retired_transfer_cannot_own_an_immediate_retry() {
        let dir = tempfile::tempdir().unwrap();
        let m = Manager::open(dir.path());
        let optional = CATALOG.iter().find(|l| l.id == "fra").unwrap();
        let old = m.begin(optional).unwrap();
        let token = old.cancellation();
        token.cancel();
        let retry = m
            .begin(optional)
            .expect("retry while the old worker drains");
        old.complete(Err(io::ErrorKind::ConnectionAborted.into()));
        token.cancel();
        assert_eq!(m.status("fra"), Status::Downloading(0));
        retry.complete(Err(io::ErrorKind::StorageFull.into()));
        assert_eq!(m.status("fra"), Status::Failed("model-storage"));
        assert!(!optional.path(&m.dir).exists());
    }
    #[test]
    fn bounded_failures_and_request_scoped_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let m = Manager::open(dir.path());
        let optional = CATALOG.iter().find(|l| l.id == "fra").unwrap();
        let old = m.begin(optional).unwrap();
        let cancel = old.cancellation();
        assert!(m.begin(optional).is_none());
        cancel.cancel();
        old.complete(Err(io::ErrorKind::Interrupted.into()));
        assert_eq!(m.status(optional.id), Status::Missing);
        for (failure, reason) in [
            (io::ErrorKind::ConnectionAborted, "model-network"),
            (io::ErrorKind::InvalidData, "model-invalid"),
            (io::ErrorKind::StorageFull, "model-storage"),
            (io::ErrorKind::PermissionDenied, "model-storage"),
        ] {
            let next = m.begin(optional).unwrap();
            cancel.cancel();
            next.complete(Err(failure.into()));
            assert_eq!(m.status(optional.id), Status::Failed(reason));
            assert!(!optional.path(&m.dir).exists());
        }
        assert_eq!(
            Manager::open(dir.path()).status(optional.id),
            Status::Missing
        );
    }
}
