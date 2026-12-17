use super::*;
use std::{
    collections::HashMap,
    io::Write,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
};
use tempfile::NamedTempFile;
mod delivery;
pub(super) use delivery::publish_new;

const WRITE: &str = "flow-write";
const STOP: &str = "flow-stopped";
// Bound concurrent codec allocations across shelves, including input inspection.
static CODEC: Mutex<()> = Mutex::new(());
#[derive(Default)]
pub(super) struct Progress {
    pub stage: AtomicUsize,
    pub done: AtomicUsize,
    pub cancel: AtomicBool,
}
impl Progress {
    fn check(&self) -> Result<()> {
        if self.cancel.load(Relaxed) {
            Err(STOP)
        } else {
            Ok(())
        }
    }
}
pub(super) fn scan(sources: Vec<crate::shelf::Source>, progress: &Progress) -> Vec<Original> {
    let mut files = vec![];
    for source in sources {
        let _guard = CODEC.lock().unwrap_or_else(|e| e.into_inner());
        if progress.check().is_err() {
            break;
        }
        files.push(Original::scan(source));
        progress.done.fetch_add(1, Relaxed);
    }
    files
}
#[derive(Clone)]
pub(super) struct Job {
    pub plan: Plan,
    pub destination: Destination,
}
#[derive(Clone)]
pub(super) enum Destination {
    Flow {
        dir: PathBuf,
        keep: bool,
        replace: bool,
    },
    Quick(Delivery),
}
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Delivery {
    Beside,
    InPlace,
    Folder(PathBuf),
    Results(PathBuf),
}
impl Delivery {
    fn supports(&self, tool: Tool) -> bool {
        match self {
            Self::InPlace => tool.can_update(),
            Self::Beside => !tool.document(),
            Self::Results(dir) => tool.document() && dir.is_absolute(),
            Self::Folder(dir) => dir.is_absolute(),
        }
    }
}
#[derive(Clone)]
pub(super) struct Published {
    pub key: Input,
    pub path: PathBuf,
    pub stamp: Stamp,
    pub before: u64,
    pub after: u64,
    pub replace: Option<Input>,
    pub unchanged: bool,
}
#[derive(Default)]
pub(super) struct Report {
    pub files: Vec<Published>,
    pub errors: Vec<(usize, String, &'static str)>,
    pub cancelled: bool,
}

struct Artifact {
    path: PathBuf,
    stamp: Stamp,
    kind: Kind,
}
struct Run<'a> {
    job: &'a Job,
    progress: &'a Progress,
    ready: HashMap<Input, Artifact>,
    temp: Option<tempfile::TempDir>,
    report: Report,
}
impl Job {
    pub fn run(&self, p: &Progress, previous: &[Published]) -> Report {
        let mut report = Report::default();
        let plan = &self.plan;
        let preview = plan.preview();
        if plan.steps.is_empty() || plan.steps.len() > MAX_STEPS {
            report.errors.push((0, String::new(), EMPTY));
            return report;
        }
        for (i, row) in preview.iter().enumerate() {
            if let Err(e) = row {
                report.errors.push((i, plan.steps[i].name.clone(), *e))
            }
        }
        if !report.errors.is_empty() {
            return report;
        }
        let temp = match &self.destination {
            Destination::Quick(destination) => {
                if plan.steps.len() != 1 || !destination.supports(plan.steps[0].tool) {
                    report.errors.push((0, String::new(), INVALID));
                    return report;
                }
                report.files.extend_from_slice(previous);
                None
            }
            Destination::Flow { dir, .. } => match tempfile::Builder::new()
                .prefix(".readydrop-")
                .tempdir_in(dir)
            {
                Ok(folder) => Some(folder),
                Err(_) => {
                    report.errors.push((0, dir.display().to_string(), WRITE));
                    return report;
                }
            },
        };
        let ready = plan
            .files
            .iter()
            .filter_map(|f| {
                let (stamp, kind) = f.info.as_ref().ok()?;
                Some((
                    f.key,
                    Artifact {
                        path: f.path.clone(),
                        stamp: stamp.clone(),
                        kind: *kind,
                    },
                ))
            })
            .collect();
        let mut run = Run {
            job: self,
            progress: p,
            ready,
            temp,
            report,
        };
        'steps: for (idx, (step, outputs)) in plan.steps.iter().zip(preview).enumerate() {
            p.stage.store(idx, Relaxed);
            for (i, item) in outputs.unwrap().into_iter().enumerate() {
                let inputs = if step.tool.document() {
                    &step.inputs[..]
                } else {
                    &step.inputs[i..=i]
                };
                let _guard = CODEC.lock().unwrap_or_else(|e| e.into_inner());
                if p.check().is_err() {
                    run.report.cancelled = true;
                    break 'steps;
                }
                // Reuse only independent completed files. A rebuilt parent always invalidates its children.
                let cached = previous.iter().find(|f| {
                    f.key == item.key && inputs.iter().all(|k| matches!(k, Input::Shelf(_)))
                });
                if run.temp.is_none() && cached.is_some() {
                    p.done.fetch_add(1, Relaxed);
                    continue;
                }
                match run.make(idx, step, inputs, &item, cached) {
                    Ok(()) => (),
                    Err(STOP) => {
                        run.report.cancelled = true;
                        break 'steps;
                    }
                    Err(e) => {
                        let name = if run.temp.is_none() {
                            run.ready
                                .get(&inputs[0])
                                .and_then(|f| f.path.file_name())
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        } else {
                            item.name
                        };
                        run.report.errors.push((idx, name, e))
                    }
                }
            }
        }
        run.report
    }
}
impl Run<'_> {
    fn make(
        &mut self,
        idx: usize,
        step: &Step,
        inputs: &[Input],
        out: &Item,
        cached: Option<&Published>,
    ) -> Result<()> {
        let mut book = step.tool.document().then(pdf::Book::new);
        let mut data = vec![];
        let mut before = 0;
        for key in inputs {
            self.progress.check()?;
            let file = self.ready.get(key).ok_or(MISSING)?;
            let bytes = match file.stamp.checked(&file.path) {
                Ok(bytes) => bytes,
                Err(e) => {
                    if self.temp.is_none() {
                        return Err(e);
                    }
                    self.report.errors.push((
                        idx,
                        file.path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        e,
                    ));
                    return Err("flow-incomplete");
                }
            };
            before += bytes.len() as u64;
            if let Some(b) = &mut book {
                b.push(&bytes, file.kind, step.options)?
            } else if step.tool == Optimize {
                data = pdf::optimize(&bytes)?
            } else {
                data = pixels::process(&bytes, step.tool, step.options)?
            }
            self.progress.done.fetch_add(1, Relaxed);
        }
        if let Some(book) = book {
            data = book.finish()?
        }
        self.progress.check()?;
        if data.len() > 128 << 20 {
            return Err(LIMIT);
        }
        let after = data.len() as u64;
        let (dir, keep, replace) = match &self.job.destination {
            Destination::Quick(destination) => {
                let (path, stamp) = self.deliver(destination, step, inputs, out, data)?;
                let replace = (!step.tool.document()).then_some(inputs[0]);
                let unchanged =
                    replace.is_some_and(|key| self.ready[&key].stamp.hash == stamp.hash);
                self.report.files.push(Published {
                    key: out.key,
                    path,
                    stamp,
                    before,
                    after,
                    replace,
                    unchanged,
                });
                return Ok(());
            }
            Destination::Flow { dir, keep, replace } => (dir, *keep, *replace),
        };
        let temp = self.temp.as_ref().ok_or(WRITE)?.path();
        let (tmp, mut ready_stamp) = delivery::stage(data, out.kind, temp, None, WRITE)?;
        self.progress.check()?;
        let path;
        if keep || idx + 1 == self.job.plan.steps.len() {
            if let Some(old) = cached.filter(|old| {
                old.stamp.hash == ready_stamp.hash && old.stamp.checked(&old.path).is_ok()
            }) {
                path = old.path.clone();
                ready_stamp = old.stamp.clone();
                self.report.files.push(old.clone());
            } else {
                path = publish_new(tmp, &dir.join(&out.name), || self.progress.check(), WRITE)?;
                let replace = (replace && self.job.plan.steps.len() == 1 && !step.tool.document())
                    .then_some(inputs[0]);
                self.report.files.push(Published {
                    key: out.key,
                    path: path.clone(),
                    stamp: ready_stamp.clone(),
                    unchanged: false,
                    before,
                    after,
                    replace,
                });
            }
        } else {
            path = temp.join(Uuid::new_v4().to_string());
            tmp.persist_noclobber(&path).map_err(|_| WRITE)?;
        }
        self.ready.insert(
            out.key,
            Artifact {
                path,
                stamp: ready_stamp,
                kind: out.kind,
            },
        );
        Ok(())
    }
}
