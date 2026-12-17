use super::super::recipes::Store;
use super::*;
use crate::shelf::{Shelf, Source};
use gpui::{App, prelude::*};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, SystemTime};
type Snapshot = HashMap<PathBuf, (u64, SystemTime)>;

#[derive(Default)]
pub(super) struct Queue {
    waiting: VecDeque<(String, PathBuf)>,
    pub progress: Progress,
    pub busy: bool,
    pub last: Option<(PathBuf, Option<String>)>,
}
impl gpui::Global for Queue {}
impl Drop for Queue {
    fn drop(&mut self) {
        self.progress.stop()
    }
}
impl Queue {
    pub fn reset(&mut self) {
        self.progress.stop();
        self.waiting.clear();
    }
    fn add(&mut self, name: &str, paths: Vec<PathBuf>) {
        let mut queued: std::collections::HashSet<_> =
            self.waiting.iter().map(|(_, p)| p.clone()).collect();
        for path in paths {
            if self.waiting.len() >= 10000 {
                self.last = Some((path, Some("flow-limit".into())));
                break;
            }
            if queued.insert(path.clone()) {
                self.waiting.push_back((name.to_owned(), path))
            }
        }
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
pub(crate) fn collect(paths: Vec<PathBuf>, cx: &mut App) {
    if let Some(name) = cx.global::<Store>().library.video.shelf.clone()
        && cx.try_global::<Queue>().is_some()
    {
        cx.global_mut::<Queue>().add(&name, paths);
    }
}
fn snapshot(path: &Path) -> Result<Snapshot> {
    let mut files = Snapshot::new();
    for entry in fs::read_dir(path).map_err(io)? {
        let e = entry.map_err(io)?;
        if eligible(&e.path()) && e.file_type().map_err(io)?.is_file() {
            if files.len() >= 10000 {
                return Err("flow-limit".into());
            }
            let meta = e.metadata().map_err(io)?;
            files.insert(e.path(), (meta.len(), meta.modified().map_err(io)?));
        }
    }
    Ok(files)
}
#[derive(Default)]
struct Watch {
    prior: Option<Snapshot>,
    done: Snapshot,
}
impl Watch {
    fn poll(&mut self, files: Snapshot) -> Vec<PathBuf> {
        let mut ready = vec![];
        if let Some(prior) = &self.prior {
            self.done.retain(|p, _| files.contains_key(p));
            for (path, id) in &files {
                if id.0 > 0 && prior.get(path) == Some(id) && self.done.get(path) != Some(id) {
                    ready.push(path.clone());
                    self.done.insert(path.clone(), *id);
                }
            }
        } else {
            self.done = files.clone()
        }
        self.prior = Some(files);
        ready
    }
}
pub(crate) fn install(cx: &mut App) {
    cx.set_global(Queue::default());
    cx.spawn(async move |cx| {
        let mut watching = None;
        let mut watch = Watch::default();
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let config = cx.update(|cx| cx.global::<Store>().library.video.folder.clone());
            if watching != config {
                watching = config.clone();
                watch = Watch::default()
            }
            if let Some((name, path)) = config {
                let folder = path.clone();
                let result = cx.background_spawn(async move { snapshot(&folder) }).await;
                cx.update(|cx| {
                    if cx.global::<Store>().library.video.folder != watching {
                        return;
                    }
                    let queue = cx.global_mut::<Queue>();
                    match result {
                        Ok(files) => queue.add(&name, watch.poll(files)),
                        Err(e) => queue.last = Some((path, Some(e))),
                    }
                });
            }
            let job = cx.update(|cx| {
                let (name, path) = cx.global_mut::<Queue>().waiting.pop_front()?;
                let steps = cx
                    .global::<Store>()
                    .library
                    .video
                    .presets
                    .get(&name)?
                    .clone();
                let q = cx.global_mut::<Queue>();
                q.busy = true;
                q.progress = Progress::default();
                Some((path, steps, q.progress.clone()))
            });
            if let Some((path, steps, p)) = job {
                let file = path.clone();
                let result = cx
                    .background_spawn(async move {
                        let source = Source {
                            path: file,
                            reference: Default::default(),
                            directory: false,
                        };
                        source.reference.remember(&source.path);
                        let rt = Runtime::get()?;
                        let r = batch::run(rt, vec![source], &steps, &p).remove(0);
                        match r.error {
                            Some(e) => Err(e),
                            None => Ok(r.files.last().ok_or(INVALID)?.path.clone()),
                        }
                    })
                    .await;
                cx.update(|cx| {
                    let q = cx.global_mut::<Queue>();
                    q.busy = false;
                    q.last = Some(match result {
                        Ok(out) => (out, None),
                        Err(e) => (path, Some(e)),
                    });
                });
            }
        }
    })
    .detach();
}
#[test]
fn baseline_stability_and_output_exclusion() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path();
    let mut w = Watch::default();
    let scan = || snapshot(path).unwrap();
    fs::write(path.join("old.mp4"), [1]).unwrap();
    assert!(w.poll(scan()).is_empty());
    let file = path.join("new.mov");
    fs::write(&file, [1]).unwrap();
    fs::write(path.join("new - ReadyDrop Video 1.mp4"), [1]).unwrap();
    assert!(w.poll(scan()).is_empty());
    fs::write(&file, [1, 2]).unwrap();
    assert!(w.poll(scan()).is_empty());
    assert_eq!(w.poll(scan()), [file]);
    assert!(w.poll(scan()).is_empty());
    assert!(Library::default().shelf.is_none() && Library::default().folder.is_none())
}
