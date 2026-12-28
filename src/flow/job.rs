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
pub(super) use delivery::{publish_new, publish_new_avoiding, write_checked, write_staged};

const WRITE: &str = "flow-write";
pub(super) const STOP: &str = "flow-stopped";
// Bound concurrent codec allocations across shelves, including input inspection.
static CODEC: Mutex<()> = Mutex::new(());
static OCR: Mutex<()> = Mutex::new(());
#[derive(Default)]
pub(super) struct Progress {
    pub stage: AtomicUsize,
    pub done: AtomicUsize,
    pub page: AtomicUsize,
    pub pages: AtomicUsize,
    pub file: AtomicUsize,
    pub cancel: AtomicBool,
}
impl Progress {
    pub(super) fn acquire(&self, ocr: bool) -> Result<std::sync::MutexGuard<'static, ()>> {
        let gate = if ocr { &OCR } else { &CODEC };
        loop {
            self.check()?;
            use std::sync::TryLockError;
            match gate.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(TryLockError::Poisoned(err)) => return Ok(err.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    std::thread::sleep(std::time::Duration::from_millis(20))
                }
            }
        }
    }
    pub(super) fn check(&self) -> Result<()> {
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
    fn supports(&self, output: QuickOutput) -> bool {
        match self {
            Self::InPlace => output == QuickOutput::CopyOrUpdate,
            Self::Beside => output != QuickOutput::Results,
            Self::Results(dir) => output == QuickOutput::Results && dir.is_absolute(),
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
    pub attempted: Option<u64>,
    pub after: u64,
    pub replace: Option<Input>,
    pub unchanged: bool,
    pub markdown: Option<Vec<&'static str>>,
    indexed_from: Option<([u8; 32], ocr::Settings)>,
}
#[derive(Default)]
pub(super) struct Report {
    pub files: Vec<Published>,
    pub intermediate_compressions: Vec<(String, u64, u64, u64)>,
    pub errors: Vec<(usize, String, &'static str)>,
    pub cancelled: bool,
    pub text: ocr::ResultText,
}

struct Artifact {
    path: PathBuf,
    stamp: Stamp,
    kind: Kind,
}
struct Run<'a> {
    models: Option<&'a Path>,
    job: &'a Job,
    previous: &'a [Published],
    progress: &'a Progress,
    ready: HashMap<Input, Artifact>,
    temp: Option<tempfile::TempDir>,
    report: Report,
}
impl Job {
    #[cfg(test)]
    pub fn run(&self, p: &Progress, previous: &[Published]) -> Report {
        self.resume(p, previous, ocr::Cache::default())
    }
    #[cfg(test)]
    pub fn resume(&self, p: &Progress, previous: &[Published], cache: ocr::Cache) -> Report {
        self.execute(p, previous, cache, None)
    }
    pub fn execute(
        &self,
        p: &Progress,
        previous: &[Published],
        cache: ocr::Cache,
        models: Option<ocr::models::Lease>,
    ) -> Report {
        let mut report = Report::default();
        report.text.cache = cache;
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
                if plan.steps.len() != 1 || !destination.supports(plan.quick_output(&plan.steps[0]))
                {
                    report.errors.push((0, String::new(), INVALID));
                    return report;
                }
                // Only carry forward live products. A prior publication key on
                // its own says nothing about the file currently at its path.
                for file in previous {
                    let _guard = CODEC.lock().unwrap_or_else(|e| e.into_inner());
                    if file.stamp.checked(&file.path).is_ok() {
                        report.files.push(file.clone());
                    }
                }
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
            models: models.as_ref().map(|m| m.directory()),
            job: self,
            previous,
            progress: p,
            ready,
            temp,
            report,
        };
        'steps: for (idx, (step, outputs)) in plan.steps.iter().zip(preview).enumerate() {
            p.stage.store(idx, Relaxed);
            p.pages.store(0, Relaxed);
            for (i, item) in outputs.unwrap().into_iter().enumerate() {
                let inputs = if step.tool.combined() {
                    &step.inputs[..]
                } else {
                    &step.inputs[i..=i]
                };
                if matches!(step.tool, Searchable | Word | Markdown) {
                    p.file.store(i + 1, Relaxed);
                    p.pages.store(0, Relaxed);
                }
                let Ok(_guard) = p.acquire(step.tool.uses_ocr() || step.tool == Markdown) else {
                    run.report.cancelled = true;
                    break 'steps;
                };
                if p.check().is_err() {
                    run.report.cancelled = true;
                    break 'steps;
                }
                // PDF conversions also verify the exact parent bytes and OCR settings on retry.
                let cached = previous.iter().find(|f| {
                    f.key == item.key
                        && (matches!(step.tool, Searchable | Word | Markdown)
                            || inputs.iter().all(|k| matches!(k, Input::Shelf(_))))
                });
                if step.tool != Extract
                    && run.temp.is_none()
                    && let Some(old) = cached
                {
                    if run.report.files.iter().any(|file| file.key == old.key) {
                        p.done.fetch_add(1, Relaxed);
                        continue;
                    }
                    // A previous in-place publication consumed its input.
                    if run
                        .ready
                        .get(&inputs[0])
                        .is_some_and(|input| input.path == old.path)
                    {
                        run.report.errors.push((idx, item.name, CHANGED));
                        continue;
                    }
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
impl Published {
    pub fn preview_markdown(&self) -> Result<String> {
        String::from_utf8(self.stamp.checked(&self.path)?).map_err(|_| INVALID)
    }
}
impl Artifact {
    fn ocr(
        &self,
        models: Option<&Path>,
        bytes: &[u8],
        step: &Step,
        input: Input,
    ) -> Result<(ocr::Document, ocr::Section)> {
        let settings = ocr::Settings {
            force: step.tool == Extract && step.options.ocr.force,
            ..step.options.ocr
        };
        let doc = ocr::Document::open(bytes, self.kind, settings, models)?;
        Ok((
            doc,
            ocr::Section {
                step: step.id,
                input,
                hash: self.stamp.hash,
                settings,
            },
        ))
    }
}
impl Run<'_> {
    fn extract(&mut self, idx: usize, step: &Step) -> Result<(Vec<u8>, u64)> {
        use std::fmt::Write as _;
        let mut output = String::new();
        let mut before = 0;
        let mut found = false;
        let start_errors = self.report.errors.len();
        let original_names = self.job.plan.choices(idx);
        for (i, key) in step.inputs.iter().enumerate() {
            self.progress.check()?;
            self.progress.pages.store(0, Relaxed);
            self.progress.file.store(i + 1, Relaxed);
            let name = original_names
                .iter()
                .find(|f| f.key == *key)
                .map(|f| f.name.replace(['\r', '\n'], " "))
                .unwrap_or_default();
            if i > 0 {
                output.push('\n');
            }
            let _ = writeln!(output, "=== File {}: {} ===", i + 1, name);
            let open = || {
                let file = self.ready.get(key).ok_or(MISSING)?;
                let bytes = file.stamp.checked(&file.path)?;
                let (doc, section) = file.ocr(self.models, &bytes, step, *key)?;
                Ok((doc, section, file.kind.pages(), bytes.len() as u64))
            };
            let (mut doc, section, pages, len) = match open() {
                Ok(v) => v,
                Err(e) => {
                    self.report.errors.push((idx, name, e));
                    output.push_str("[File failed]\n");
                    continue;
                }
            };
            before += len;
            self.progress.page.store(0, Relaxed);
            self.progress.pages.store(pages, Relaxed);
            for n in 0..pages {
                self.progress.check()?;
                self.progress.page.store(n + 1, Relaxed);
                let _ = writeln!(output, "--- Page {} ---", n + 1);
                let text = &mut self.report.text;
                let count = text.native + text.recognized;
                match text.page(&mut doc, &section, n, self.progress) {
                    Ok(s) => {
                        output.push_str(s);
                        found |= text.native + text.recognized > count;
                    }
                    Err(STOP) => return Err(STOP),
                    Err(e) => {
                        self.report
                            .errors
                            .push((idx, format!("{} · {}", name, n + 1), e));
                        output.push_str("[Page failed]");
                    }
                }
                output.push('\n');
            }
            self.progress.done.fetch_add(1, Relaxed);
        }
        let partial = self.report.errors.len() != start_errors;
        if !found {
            return Err(if partial {
                "flow-incomplete"
            } else if self.report.text.empty > 0 {
                "ocr-empty"
            } else {
                "ocr-blank"
            });
        }
        if idx + 1 == self.job.plan.steps.len() {
            self.report.text.preview = Some(output.clone());
        }
        if partial {
            return Err("flow-incomplete");
        }
        Ok((output.into_bytes(), before))
    }
    fn make(
        &mut self,
        idx: usize,
        step: &Step,
        inputs: &[Input],
        out: &Item,
        cached: Option<&Published>,
    ) -> Result<()> {
        if step.tool == Extract {
            let (text, before) = self.extract(idx, step)?;
            return self.store((idx, step), inputs, out, cached, text, (before, None));
        }
        if step.tool == Markdown {
            let key = inputs[0];
            let f = self.ready.get(&key).ok_or(MISSING)?;
            let bytes = f.stamp.checked(&f.path)?;
            if self.temp.is_some()
                && let Some(old) = cached
                    .filter(|old| old.markdown.is_some() && old.stamp.checked(&old.path).is_ok())
            {
                self.report.files.push(old.clone());
                self.progress.done.fetch_add(1, Relaxed);
                return Ok(());
            }
            let (md, notes) = markdown::convert(
                &bytes,
                f.kind,
                step.options,
                step.sheets.get(&key).map(Vec::as_slice),
                self.models,
                self.progress,
            )?;
            self.store(
                (idx, step),
                inputs,
                out,
                cached,
                md,
                (bytes.len() as u64, None),
            )?;
            if let Some(published) = self.report.files.last_mut().filter(|f| f.key == out.key) {
                published.markdown = Some(notes)
            }
            self.progress.done.fetch_add(1, Relaxed);
            return Ok(());
        }
        let mut book = step.tool.document().then(pdf::Book::new);
        let mut data = vec![];
        let mut attempted = None;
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
            } else if matches!(step.tool, Searchable | Word) {
                if let Some(old) = cached.filter(|old| {
                    old.indexed_from == Some((file.stamp.hash, step.options.ocr))
                        && old.stamp.checked(&old.path).is_ok()
                }) {
                    self.ready.insert(
                        out.key,
                        Artifact {
                            path: old.path.clone(),
                            stamp: old.stamp.clone(),
                            kind: out.kind,
                        },
                    );
                    self.report.files.push(old.clone());
                    self.progress.done.fetch_add(1, Relaxed);
                    return Ok(());
                }
                let pages = file.kind.pages();
                let (mut doc, section) = file.ocr(self.models, &bytes, step, *key)?;
                self.progress.page.store(0, Relaxed);
                self.progress.pages.store(pages, Relaxed);
                if step.tool == Word {
                    data = word::convert(&mut doc, self.progress)?;
                } else {
                    let mut overlay = pdf::searchable::Overlay::new(&bytes, pages)?;
                    for n in 0..pages {
                        self.progress.check()?;
                        self.progress.page.store(n + 1, Relaxed);
                        if let Some(layout) =
                            self.report
                                .text
                                .layer(&mut doc, &section, n, self.progress)?
                        {
                            overlay.add(n, layout)?;
                        }
                    }
                    self.progress.check()?;
                    data = overlay.finish(bytes)?;
                }
            } else if step.tool == Optimize {
                data = pdf::optimize(&bytes)?
            } else {
                data = pixels::process(&bytes, step.tool, step.options)?;
                if step.tool == Compress {
                    attempted = Some(data.len() as u64);
                    data = pixels::smaller(bytes, data);
                }
            }
            self.progress.done.fetch_add(1, Relaxed);
        }
        if let Some(book) = book {
            data = book.finish()?
        }
        self.store((idx, step), inputs, out, cached, data, (before, attempted))
    }
    fn store(
        &mut self,
        (idx, step): (usize, &Step),
        inputs: &[Input],
        out: &Item,
        cached: Option<&Published>,
        data: Vec<u8>,
        (before, attempted): (u64, Option<u64>),
    ) -> Result<()> {
        self.progress.check()?;
        if data.len() > 128 << 20 {
            return Err(LIMIT);
        }
        let after = data.len() as u64;
        let (dir, keep, replace) = match &self.job.destination {
            Destination::Quick(destination) => {
                let (path, stamp) = self.deliver(destination, step, inputs, out, data)?;
                let replace = (!step.tool.combined()).then_some(inputs[0]);
                let unchanged =
                    replace.is_some_and(|key| self.ready[&key].stamp.hash == stamp.hash);
                self.report.files.push(Published {
                    key: out.key,
                    path,
                    stamp,
                    before,
                    attempted,
                    after,
                    replace,
                    unchanged,
                    markdown: None,
                    indexed_from: None,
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
                let replace = (replace && self.job.plan.steps.len() == 1 && !step.tool.combined())
                    .then_some(inputs[0]);
                self.report.files.push(Published {
                    key: out.key,
                    path: path.clone(),
                    stamp: ready_stamp.clone(),
                    unchanged: attempted.is_some() && after == before,
                    attempted,
                    markdown: None,
                    indexed_from: (matches!(step.tool, Searchable | Word))
                        .then(|| (self.ready[&inputs[0]].stamp.hash, step.options.ocr)),
                    before,
                    after,
                    replace,
                });
            }
        } else {
            path = temp.join(Uuid::new_v4().to_string());
            tmp.persist_noclobber(&path).map_err(|_| WRITE)?;
            if let Some(size) = attempted {
                self.report
                    .intermediate_compressions
                    .push((out.name.clone(), before, size, after));
            }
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
