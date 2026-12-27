use super::super::{
    job::Delivery,
    recipes::Store,
    ui::{present::with_shelf, quick::Show},
};
use super::*;
use crate::shelf::{Shelf, Source};
use gpui::{App, prelude::*};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, SystemTime};
type Version = (u64, SystemTime);
type Snapshot = HashMap<PathBuf, Version>;

#[derive(Clone, PartialEq, Eq, Hash)]
enum Origin {
    Shelf(Uuid),
    Folder(PathBuf, Version),
}
#[derive(Clone)]
struct Job {
    name: String,
    source: Source,
    origin: Origin,
}
impl Job {
    fn enabled(&self, lib: &Library) -> bool {
        lib.presets.contains_key(&self.name)
            && match &self.origin {
                Origin::Shelf(_) => lib.shelf.as_ref() == Some(&self.name),
                Origin::Folder(dir, _) => lib
                    .folder
                    .as_ref()
                    .is_some_and(|(name, path)| name == &self.name && path == dir),
            }
    }
    fn run(&self, recipe: &Recipe, p: &Progress) -> Result<batch::Report> {
        p.check()?;
        let source = self.source.clone();
        source.reference.remember(&source.path);
        if let Origin::Folder(_, expected) = self.origin {
            let metadata = source.checked_metadata()?;
            if (metadata.len(), metadata.modified().map_err(io)?) != expected {
                return Err("transfer-changed".into());
            }
        }
        let task = recipe.task(source)?;
        let rt = Runtime::get()?;
        Ok(batch::run(rt, vec![task], &Delivery::Beside, p, vec![]).remove(0))
    }
}
#[derive(PartialEq, Debug, Clone, Copy)]
enum Outcome {
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Default)]
pub(super) struct Queue {
    waiting: VecDeque<Job>,
    running: Option<Job>,
    watch: Watch,
    pub progress: Progress,
    pub last: Option<(PathBuf, Option<String>)>,
}
impl gpui::Global for Queue {}
impl Drop for Queue {
    fn drop(&mut self) {
        self.progress.stop()
    }
}
impl Queue {
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub fn reconcile(&mut self, lib: &Library) {
        self.waiting.retain(|job| job.enabled(lib));
        if self.running.as_ref().is_some_and(|job| !job.enabled(lib)) {
            self.progress.stop();
        }
        let dir = lib.folder.as_ref().map(|(_, dir)| dir);
        if self.watch.dir.as_ref() != dir {
            self.watch = Watch {
                dir: dir.cloned(),
                ..Default::default()
            };
        }
    }
    fn add(&mut self, jobs: impl IntoIterator<Item = Job>) {
        let key = |j: &Job| (j.origin.clone(), j.source.path.clone());
        let mut queued: HashSet<_> = self.waiting.iter().chain(&self.running).map(key).collect();
        for job in jobs {
            if self.waiting.len() >= 10000 {
                self.last = Some((job.source.path, Some("flow-limit".into())));
                break;
            }
            if queued.insert(key(&job)) {
                self.waiting.push_back(job);
            }
        }
    }
    fn poll(&mut self, name: &str, dir: &Path, files: Snapshot) {
        if self.watch.dir.as_deref() != Some(dir) {
            return;
        }
        let stable = self.watch.poll(files);
        self.add(stable.into_iter().map(|(path, id)| Job {
            name: name.to_owned(),
            source: Source {
                content: Default::default(),
                path,
                directory: false,
                reference: Default::default(),
            },
            origin: Origin::Folder(dir.to_owned(), id),
        }));
    }
    fn begin(&mut self) -> Option<(Job, Progress)> {
        if self.busy() {
            return None;
        }
        let job = self.waiting.pop_front()?;
        self.running = Some(job.clone());
        self.progress = Progress::default();
        Some((job, self.progress.clone()))
    }
    fn finish(&mut self, result: &Result<batch::Report>) {
        let Some(job) = self.running.take() else {
            return;
        };
        let (path, error) = match result {
            Ok(report) if report.error.is_none() && !report.files.is_empty() => {
                (report.files.last().unwrap().path.clone(), None)
            }
            Ok(report) => (
                job.source.path.clone(),
                Some(report.error.clone().unwrap_or_else(|| INVALID.into())),
            ),
            Err(e) => (job.source.path.clone(), Some(e.clone())),
        };
        let outcome = match error.as_deref() {
            None => Outcome::Succeeded,
            Some(CANCEL) => Outcome::Cancelled,
            _ => Outcome::Failed,
        };
        if let Origin::Folder(dir, id) = job.origin
            && self.watch.dir.as_ref() == Some(&dir)
        {
            self.watch.finished.insert(job.source.path, (id, outcome));
        }
        self.last = Some((path, error));
    }
}
fn eligible(path: &Path) -> bool {
    path.is_absolute() && is_video(path) && !batch::output(path)
}
pub(crate) fn incoming(paths: &[PathBuf], shelf: &Shelf, cx: &App) -> Vec<PathBuf> {
    if cx
        .try_global::<Store>()
        .is_none_or(|s| s.library.video.shelf.is_none())
    {
        return vec![];
    }
    paths
        .iter()
        .filter(|p| eligible(p) && !shelf.items.iter().any(|i| i.path == **p))
        .cloned()
        .collect()
}
pub(crate) fn collect(id: Uuid, shelf: &Shelf, paths: Vec<PathBuf>, cx: &mut App) {
    if let Some(name) = cx.global::<Store>().library.video.shelf.clone()
        && cx.try_global::<Queue>().is_some()
    {
        cx.global_mut::<Queue>()
            .add(
                shelf
                    .items
                    .iter()
                    .filter(|i| paths.contains(&i.path))
                    .map(|item| Job {
                        name: name.clone(),
                        source: item.source(),
                        origin: Origin::Shelf(id),
                    }),
            );
    }
}
fn snapshot(path: &Path) -> Result<Snapshot> {
    let mut files = Snapshot::new();
    for entry in fs::read_dir(path).map_err(io)? {
        let e = entry.map_err(io)?;
        let path = e.path();
        if eligible(&path) && e.file_type().map_err(io)?.is_file() {
            if files.len() >= 10000 {
                return Err("flow-limit".into());
            }
            let meta = e.metadata().map_err(io)?;
            files.insert(path, (meta.len(), meta.modified().map_err(io)?));
        }
    }
    Ok(files)
}
#[derive(Default)]
struct Watch {
    dir: Option<PathBuf>,
    prior: Option<Snapshot>,
    baseline: Snapshot,
    finished: HashMap<PathBuf, (Version, Outcome)>,
    #[cfg(test)]
    traversals: usize,
}
impl Watch {
    fn poll(&mut self, files: Snapshot) -> Vec<(PathBuf, Version)> {
        let mut ready = vec![];
        if let Some(prior) = &self.prior {
            self.baseline.retain(|p, id| files.get(p) == Some(id));
            // Count the union: a late completion can overlap the baseline.
            let mut covered = self.baseline.len();
            self.finished.retain(|p, (id, _)| {
                let current = files.get(p) == Some(id);
                if current && !self.baseline.contains_key(p) {
                    covered += 1;
                }
                current
            });
            if covered < files.len() {
                #[cfg(test)]
                {
                    self.traversals += 1;
                }
                for (path, id) in &files {
                    if id.0 > 0
                        && prior.get(path) == Some(id)
                        && !self.baseline.contains_key(path)
                        && !self.finished.contains_key(path)
                    {
                        ready.push((path.clone(), *id));
                    }
                }
            }
        } else {
            self.baseline = files.clone();
        }
        self.prior = Some(files);
        ready
    }
}
fn complete(job: &Job, result: Result<batch::Report>, cx: &mut App) {
    if let Origin::Shelf(id) = job.origin
        && let Ok(report) = &result
        && !report.files.is_empty()
    {
        let outputs = ui::publications(std::slice::from_ref(report), true);
        with_shelf(id, cx, |view, w, cx| {
            outputs.publish(Show::Current, view, w, cx)
        });
    }
    cx.global_mut::<Queue>().finish(&result);
}
pub(crate) fn outstanding(cx: &App) -> bool {
    cx.try_global::<Queue>()
        .is_some_and(|q| q.busy() || !q.waiting.is_empty())
}
pub(crate) fn install(cx: &mut App) {
    let mut queue = Queue::default();
    queue.reconcile(&cx.global::<Store>().library.video);
    cx.set_global(queue);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            if cx.update(|cx| crate::updates::installing(cx)) {
                continue;
            }
            let config = cx.update(|cx| cx.global::<Store>().library.video.folder.clone());
            if let Some((name, path)) = config {
                let folder = path.clone();
                let result = cx.background_spawn(async move { snapshot(&folder) }).await;
                cx.update(|cx| {
                    if !cx
                        .global::<Store>()
                        .library
                        .video
                        .folder
                        .as_ref()
                        .is_some_and(|(k, f)| *k == name && *f == path)
                    {
                        return;
                    }
                    if crate::updates::installing(cx) {
                        return;
                    }
                    let queue = cx.global_mut::<Queue>();
                    match result {
                        Ok(files) => queue.poll(&name, &path, files),
                        Err(e) => queue.last = Some((path, Some(e))),
                    }
                });
            }
            let next = cx.update(|cx| {
                if crate::updates::installing(cx) {
                    return None;
                }
                let (job, p) = cx.global_mut::<Queue>().begin()?;
                let recipe = cx
                    .global::<Store>()
                    .library
                    .video
                    .presets
                    .get(&job.name)
                    .cloned();
                let work = job.clone();
                let task = p.spawn(cx, move |p| work.run(&recipe.ok_or(INVALID)?, &p));
                Some((job, task))
            });
            if let Some((job, task)) = next {
                let result = task.await;
                cx.update(|cx| complete(&job, result, cx));
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ShelfWindow;
    fn preset(file: &Path) -> Recipe {
        let source = Source {
            content: Default::default(),
            path: file.to_owned(),
            directory: false,
            reference: Default::default(),
        };
        let mut plan = Plan {
            files: vec![adapter::Clip::new(source, true)],
            steps: vec![],
        };
        plan.append(Step::new(Tool::Mute));
        plan.recipe()
    }
    #[test]
    fn unchanged_folder_still_detects_replacements_and_reappearing_files() {
        let path = PathBuf::from("a.mp4");
        let snapshot = |n| Snapshot::from([(path.clone(), (n, SystemTime::UNIX_EPOCH))]);
        let mut watch = Watch::default();
        assert!(watch.poll(snapshot(1)).is_empty());
        assert!(watch.poll(snapshot(1)).is_empty());
        assert!(watch.poll(snapshot(2)).is_empty());
        let changed = (path.clone(), (2, SystemTime::UNIX_EPOCH));
        assert_eq!(watch.poll(snapshot(2)), std::slice::from_ref(&changed));
        watch
            .finished
            .insert(path.clone(), (changed.1, Outcome::Succeeded));
        assert!(watch.poll(snapshot(2)).is_empty());
        assert!(watch.poll(Snapshot::new()).is_empty());
        assert!(watch.poll(snapshot(2)).is_empty());
        assert_eq!(watch.poll(snapshot(2)), [changed]);
    }

    #[test]
    fn finished_versions_skip_traversal_without_hiding_untracked_files() {
        let version = |n| (n, SystemTime::UNIX_EPOCH);
        let a = PathBuf::from("a.mp4");
        let b = PathBuf::from("b.mp4");
        let c = PathBuf::from("c.mp4");
        let mut files = Snapshot::from([(a.clone(), version(1)), (b.clone(), version(1))]);
        let mut watch = Watch::default();
        assert!(watch.poll(files.clone()).is_empty());
        files.insert(a.clone(), version(2));
        assert!(watch.poll(files.clone()).is_empty());
        assert_eq!(watch.poll(files.clone()), [(a.clone(), version(2))]);
        watch
            .finished
            .insert(a.clone(), (version(2), Outcome::Succeeded));
        let before = watch.traversals;
        assert!(watch.poll(files.clone()).is_empty());
        assert_eq!(watch.traversals, before);

        // A late completion may also be represented in the baseline.
        watch
            .finished
            .insert(b.clone(), (version(1), Outcome::Cancelled));
        files.insert(c.clone(), version(0));
        assert!(watch.poll(files.clone()).is_empty());
        assert!(watch.poll(files.clone()).is_empty());
        for size in [4, 7] {
            files.insert(c.clone(), version(size));
            assert!(watch.poll(files.clone()).is_empty());
        }
        assert_eq!(watch.poll(files.clone()), [(c.clone(), version(7))]);
        watch
            .finished
            .insert(c.clone(), (version(7), Outcome::Failed));
        assert!(watch.poll(files.clone()).is_empty());
        files.remove(&c);
        let d = PathBuf::from("d.mp4");
        files.insert(d.clone(), version(7));
        assert!(watch.poll(files.clone()).is_empty());
        assert!(!watch.finished.contains_key(&c));
        assert_eq!(watch.poll(files), [(d, version(7))]);
    }

    #[test]
    fn unrelated_shelf_change_preserves_folder_jobs_until_success() {
        let Some(rt) = super::super::tests::rt() else {
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let original = super::super::tests::fixture(rt, dir);
        let mut lib = Library::default();
        lib.presets.insert("A".into(), preset(&original));
        lib.presets.insert("B".into(), preset(&original));
        lib.folder = Some(("A".into(), dir.to_owned()));
        let mut q = Queue::default();
        q.reconcile(&lib);
        let scan = |q: &mut Queue| q.poll("A", dir, snapshot(dir).unwrap());
        scan(&mut q);
        let a = dir.join("a.mp4");
        let b = dir.join("b.mp4");
        for f in [&a, &b] {
            fs::copy(&original, f).unwrap();
        }
        scan(&mut q);
        assert!(q.waiting.is_empty());
        scan(&mut q);
        lib.shelf = Some("B".into());
        q.reconcile(&lib);
        scan(&mut q);
        assert_eq!(q.waiting.len(), 2);
        assert!(q.watch.finished.is_empty());
        for i in 0..2 {
            let (job, p) = q.begin().unwrap();
            assert!(q.busy());
            assert_eq!(job.name, "A");
            if i == 0 {
                lib.shelf = None;
                lib.presets.remove("B");
                q.reconcile(&lib);
                assert_eq!(q.waiting.len(), 1);
                assert!(p.check().is_ok());
            }
            let result = job.run(&lib.presets["A"], &p);
            let report = result.as_ref().unwrap();
            assert_eq!(report.error, None);
            assert!(batch::output(&report.files[0].path));
            q.finish(&result);
            assert!(!q.busy());
            assert_eq!(q.watch.finished[&job.source.path].1, Outcome::Succeeded);
        }
        scan(&mut q);
        scan(&mut q);
        assert!(q.waiting.is_empty());
        assert_eq!(q.watch.finished.len(), 2);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 5);
    }
    #[test]
    fn dequeued_is_not_finished_and_failures_are_distinct() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let file = dir.join("a.mp4");
        let mut lib = Library::default();
        for name in ["A", "B"] {
            lib.presets.insert(name.into(), preset(&file));
        }
        lib.folder = Some(("A".into(), dir.to_owned()));
        let mut q = Queue::default();
        q.reconcile(&lib);
        q.poll("A", dir, snapshot(dir).unwrap());
        fs::write(&file, [1]).unwrap();
        for _ in 0..2 {
            q.poll("A", dir, snapshot(dir).unwrap());
        }
        assert_eq!(q.waiting.len(), 1);
        lib.folder = Some(("B".into(), dir.to_owned()));
        q.reconcile(&lib);
        assert!(q.watch.finished.is_empty() && q.waiting.is_empty());
        q.poll("B", dir, snapshot(dir).unwrap());
        let (job, _) = q.begin().unwrap();
        assert_eq!(job.name, "B");
        q.finish(&Err("flow-write".into()));
        assert_eq!(q.watch.finished[&file].1, Outcome::Failed);
        fs::write(&file, [1, 2]).unwrap();
        for _ in 0..2 {
            q.poll("B", dir, snapshot(dir).unwrap());
        }
        let (_, p) = q.begin().unwrap();
        p.stop();
        q.finish(&Err(CANCEL.into()));
        assert_eq!(q.watch.finished[&file].1, Outcome::Cancelled);
        assert!(!q.busy());
        assert!(Library::default().shelf.is_none() && Library::default().folder.is_none());
    }
    #[gpui::test]
    fn auto_returns_only_to_origin_and_never_queues_its_output(cx: &mut gpui::TestAppContext) {
        let Some(rt) = super::super::tests::rt() else {
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let file = super::super::tests::fixture(rt, d.path());
        let recipe = preset(&file);
        cx.update(|cx| {
            super::super::super::ui::install(cx, d.path().join("flows.json"));
            cx.set_global(Queue::default());
            let lib = &mut cx.global_mut::<Store>().library.video;
            lib.presets.insert("test".into(), recipe.clone());
            lib.shelf = Some("test".into());
        });
        let (other, other_w) = cx.add_window_view(ShelfWindow::new);
        other_w.update(|_, cx| other.update(cx, |v, _| v.shelf.add(std::slice::from_ref(&file))));
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|w, cx| owner.update(cx, |v, cx| v.collect(std::slice::from_ref(&file), w, cx)));
        let (job, p) = cx.update(|cx| cx.global_mut::<Queue>().begin().unwrap());
        let result = job.run(&recipe, &p);
        let output = result.as_ref().unwrap().files[0].path.clone();
        cx.update(|cx| {
            complete(&job, result, cx);
            let item = &owner.read(cx).shelf.items[0];
            assert_eq!(item.path, output);
            assert!(item.selected && item.available());
            assert_eq!(other.read(cx).shelf.items[0].path, file);
            assert!(cx.global::<Queue>().waiting.is_empty());
            assert!(!eligible(&output));
        });
        assert!(file.is_file());
    }
}
