use super::super::job::{self, Delivery};
use super::*;
use crate::identity::Identity;
use crate::shelf::Source;
use engine::{Product, Render};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::time::SystemTime;

#[derive(Clone, PartialEq)]
pub(super) struct Receipt {
    pub(super) identity: Identity,
    hash: [u8; 32],
    bytes: u64,
}

impl Receipt {
    pub fn matches_path(&self, path: &Path) -> bool {
        Identity::at(path)
            .is_ok_and(|(id, m)| id == self.identity && m.is_file() && m.len() == self.bytes)
    }

    fn read(path: &Path, p: &Progress) -> Result<Self> {
        let (identity, meta) = Identity::at(path).map_err(io)?;
        if !meta.is_file() {
            return Err("transfer-changed".into());
        }
        let file = fs::File::open(path).map_err(io)?;
        if Identity::of(&file).map_err(io)? != identity {
            return Err("transfer-changed".into());
        }
        let bytes = meta.len();
        let hash = transfer(file, std::io::sink(), bytes, p)?;
        let receipt = Self {
            identity,
            bytes,
            hash,
        };
        if !receipt.matches_path(path) {
            return Err("transfer-changed".into());
        }
        Ok(receipt)
    }

    pub fn verify(&self, path: &Path, p: &Progress) -> Result<()> {
        if !self.matches_path(path) || *self != Self::read(path, p)? {
            return Err("transfer-changed".into());
        }
        Ok(())
    }
}

fn transfer(input: fs::File, mut output: impl Write, bytes: u64, p: &Progress) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    engine::stream(input, bytes, p, |chunk| {
        hash.update(chunk);
        output.write_all(chunk)
    })?;
    Ok(hash.finalize().into())
}

pub(super) struct ResultFile {
    pub path: PathBuf,
    pub before: Info,
    pub after: Info,
    pub note: String,
    pub key: Input,
    stage: usize,
    pub receipt: Receipt,
    pub reused: bool,
}
pub(super) struct Report {
    pub source: Source,
    source_version: Option<Receipt>,
    pub files: Vec<ResultFile>,
    pub missing: Vec<usize>,
    // Keep unverified receipts across cancellation, out of Results and delivery.
    unchecked: Vec<ResultFile>,
    // A shelf reference can outlive a removed output and a failed rebuild.
    retired: Vec<PathBuf>,
    pub error: Option<String>,
}
impl Report {
    pub fn invalidate(&mut self, index: usize) {
        let file = self.files.remove(index);
        self.missing.push(file.stage);
        self.unchecked.push(file);
        self.error.get_or_insert_with(|| "transfer-changed".into());
    }
}
pub(super) fn output(p: &Path) -> bool {
    p.file_stem()
        .is_some_and(|s| s.to_string_lossy().contains(" - ReadyDrop Video "))
}
fn group_end(task: &Task, mut n: usize) -> usize {
    let steps = &task.steps;
    let first = n;
    while let Some(next) = steps.get(n + 1) {
        let current = &steps[n];
        // Strip edits the group's output. A leading strip needs a private source copy.
        let pending_strip = steps[first..=n].iter().any(|s| s.tool == Tool::Strip);
        if current.keep
            || task.links[n + 1].from != Some(n)
            || task.links.iter().filter(|s| s.from == Some(n)).count() != 1
            || !matches!(
                current.tool,
                Tool::Resize | Tool::Crop | Tool::Watermark | Tool::Mute | Tool::Strip
            )
            || !matches!(
                next.tool,
                Tool::Resize
                    | Tool::Crop
                    | Tool::Watermark
                    | Tool::Mute
                    | Tool::Strip
                    | Tool::Compress
                    | Tool::Convert
            )
            || steps[first].tool == Tool::Strip
            || (next.tool == Tool::Convert && pending_strip)
        {
            break;
        }
        n += 1;
    }
    n
}
fn stamp(source: &Source) -> Result<(u64, SystemTime)> {
    let meta = source.checked_metadata()?;
    if !meta.is_file() || !is_video(&source.path) {
        return Err(INVALID.into());
    }
    Ok((meta.len(), meta.modified().map_err(io)?))
}
#[cfg(test)]
pub(super) fn save(
    src: &Path,
    product: &Product,
    n: usize,
    p: &Progress,
    delivery: &Delivery,
) -> Result<(PathBuf, Receipt)> {
    save_to(src, product, n, p, delivery, &Default::default())
}
fn save_to(
    src: &Path,
    product: &Product,
    n: usize,
    p: &Progress,
    delivery: &Delivery,
    reserved: &std::collections::HashSet<PathBuf>,
) -> Result<(PathBuf, Receipt)> {
    let (root, error) = delivery.location(src)?;
    let name: String = src
        .file_stem()
        .ok_or(INVALID)?
        .to_string_lossy()
        .chars()
        .take(48)
        .collect();
    let path = root.join(format!(
        "{name} - ReadyDrop Video {}.{}",
        n + 1,
        product.info.container.ext()
    ));
    let mut tmp = tempfile::NamedTempFile::new_in(root).map_err(|_| error)?;
    let bytes = product.info.bytes;
    let hash = transfer(
        fs::File::open(&product.path).map_err(io)?,
        tmp.as_file_mut(),
        bytes,
        p,
    )?;
    tmp.as_file().sync_all().map_err(io)?;
    let receipt = Receipt {
        identity: Identity::of(tmp.as_file()).map_err(io)?,
        hash,
        bytes,
    };
    let path = job::publish_new_avoiding(
        tmp,
        &path,
        || p.check().map_err(|_| CANCEL),
        error,
        |name| reserved.contains(name),
    )?;
    Ok((path, receipt))
}
fn render(
    rt: &Runtime,
    task: &Task,
    id: (u64, SystemTime),
    dir: &Path,
    p: &Progress,
) -> Result<(Info, Vec<Option<Product>>)> {
    let source = &task.source;
    let steps = &task.steps;
    let initial = rt.probe(&source.path, p)?;
    let mut products: Vec<Option<Product>> = (0..steps.len()).map(|_| None).collect();
    let mut n = 0;
    let mut notes = Vec::new();
    while n < steps.len() {
        let (path, info) = match task.links[n].from {
            None => (&source.path, &initial),
            Some(index) => {
                let r = products[index].as_ref().ok_or(INVALID)?;
                (&r.path, &r.info)
            }
        };
        let end = group_end(task, n);
        p.stage.store((task.links[end].stage + 1) as u64, Relaxed);
        let mut result = Render {
            rt,
            source: path,
            info,
            steps: &steps[n..=end],
            progress: p,
        }
        .make(dir)?;
        if !p.sample && steps[end].tool == Tool::Compress && result.info.bytes >= info.bytes {
            return Err(format!(
                "video-no-win|{}",
                crate::shelf::file_size_change(info.bytes, result.info.bytes)
            ));
        }
        notes.push(format!(
            "{}–{} {}",
            task.links[n].stage + 1,
            task.links[end].stage + 1,
            result.note
        ));
        result.note = notes.join("\n");
        products[end] = Some(result);
        n = end + 1;
    }
    if id != stamp(source)? {
        return Err("transfer-changed".into());
    }
    Ok((initial, products))
}
static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn permit(p: &Progress) -> Result<std::sync::MutexGuard<'static, ()>> {
    loop {
        p.check()?;
        match BUSY.try_lock() {
            Ok(g) => return Ok(g),
            Err(std::sync::TryLockError::Poisoned(g)) => return Ok(g.into_inner()),
            _ => std::thread::sleep(std::time::Duration::from_millis(70)),
        }
    }
}
fn one(
    rt: &Runtime,
    task: &Task,
    p: &Progress,
    report: &mut Report,
    mut publish: impl FnMut(&Product, usize) -> Result<(PathBuf, Receipt)>,
) -> Result<()> {
    let _guard = permit(p)?;
    // Validate the input before admitting any retained output to this attempt.
    let path = &task.source.path;
    let id = stamp(&task.source)?;
    if let Some(version) = &report.source_version {
        version.verify(path, p)?;
    } else {
        let version = Receipt::read(path, p)?;
        if id != stamp(&task.source)? {
            return Err("transfer-changed".into());
        }
        report.source_version = Some(version);
    }
    while let Some(file) = report.unchecked.last() {
        let valid = file.receipt.verify(&file.path, p).is_ok();
        p.check()?;
        let mut file = report.unchecked.pop().unwrap();
        if valid {
            file.reused = true;
            report.files.push(file);
        } else {
            report.retired.push(file.path);
        }
    }
    if !report.files.is_empty()
        && task
            .links
            .iter()
            .filter(|l| l.publish)
            .all(|l| report.files.iter().any(|f| f.key == l.key))
    {
        return Ok(());
    }
    let dir = tempfile::tempdir().map_err(io)?;
    let (before, products) = render(rt, task, id, dir.path(), p)?;
    for (link, product) in task.links.iter().zip(products) {
        if !link.publish || report.files.iter().any(|f| f.key == link.key) {
            continue;
        }
        p.check()?;
        let product = product.ok_or(INVALID)?;
        let (path, receipt) = publish(&product, link.stage)?;
        report.files.push(ResultFile {
            key: link.key,
            stage: link.stage,
            receipt,
            reused: false,
            path,
            before: before.clone(),
            after: product.info,
            note: product.note,
        });
    }
    Ok(())
}

pub(super) fn run(
    rt: &Runtime,
    tasks: Vec<Task>,
    delivery: &Delivery,
    p: &Progress,
    prior: Vec<Report>,
) -> Vec<Report> {
    let reserved = prior
        .iter()
        .flat_map(|r| {
            r.files
                .iter()
                .chain(&r.unchecked)
                .map(|f| &f.path)
                .chain(&r.retired)
        })
        .cloned()
        .collect();
    execute(rt, tasks, p, prior, |src, product, n| {
        save_to(src, product, n, p, delivery, &reserved)
    })
}

pub(super) fn execute(
    rt: &Runtime,
    tasks: Vec<Task>,
    p: &Progress,
    prior: Vec<Report>,
    mut publish: impl FnMut(&Path, &Product, usize) -> Result<(PathBuf, Receipt)>,
) -> Vec<Report> {
    let mut previous: std::collections::HashMap<_, _> = prior
        .into_iter()
        .map(|r| (r.source.path.clone(), r))
        .collect();
    let mut reports: Vec<_> = tasks
        .into_iter()
        .enumerate()
        .map(|(i, task)| {
            p.item.store((i + 1) as u64, Relaxed);
            let mut report = Report {
                source: task.source.clone(),
                source_version: None,
                files: vec![],
                missing: vec![],
                unchecked: vec![],
                retired: vec![],
                error: None,
            };
            if let Some(old) = previous.remove(&task.source.path) {
                report.source_version = old.source_version;
                report.retired = old.retired;
                report.unchecked = old
                    .files
                    .into_iter()
                    .chain(old.unchecked)
                    .filter(|f| task.links.iter().any(|l| l.publish && l.key == f.key))
                    .collect();
            }
            report.error = one(rt, &task, p, &mut report, |product, n| {
                publish(&task.source.path, product, n)
            })
            .err();
            report
                .files
                .sort_by_key(|file| task.links.iter().position(|l| l.key == file.key));
            report.missing = task
                .links
                .iter()
                .filter(|l| l.publish && !report.files.iter().any(|f| f.key == l.key))
                .map(|l| l.stage)
                .collect();
            if report.error.is_none() && (report.files.is_empty() || !report.missing.is_empty()) {
                report.error = Some(INVALID.into());
            }
            report
        })
        .collect();
    // An earlier source can move while later sources are encoding.
    for report in &mut reports {
        for i in (0..report.files.len()).rev() {
            let f = &report.files[i];
            if !f.receipt.matches_path(&f.path) {
                report.invalidate(i);
            }
        }
    }
    reports
}
pub(super) struct Frame {
    pub path: PathBuf,
    pub dims: (u32, u32),
    _dir: tempfile::TempDir,
}
pub(super) fn preview(
    rt: &Runtime,
    source: &Source,
    steps: &[Step],
    p: &Progress,
) -> Result<Frame> {
    let _guard = permit(p)?;
    let dir = tempfile::tempdir().map_err(io)?;
    let (file, i) = if steps.is_empty() {
        (source.path.clone(), rt.probe(&source.path, p)?)
    } else {
        let mut plan = Plan {
            files: vec![adapter::Clip::new(source.clone(), true)],
            steps: vec![],
        };
        for s in steps {
            plan.append(s.clone());
        }
        let task = plan.tasks()?.pop().ok_or(INVALID)?;
        let (_, mut output) = render(rt, &task, stamp(source)?, dir.path(), p)?;
        let r = output.pop().flatten().ok_or(INVALID)?;
        (r.path, r.info)
    };
    let dims = i.dims();
    let gif = i.container == Container::Gif;
    let path = dir.path().join(if gif { "frame.gif" } else { "frame.png" });
    let mut cmd = rt.command();
    cmd.current_dir(dir.path())
        .args(["-protocol_whitelist", "file,pipe", "-threads", "2", "-i"])
        .arg(file)
        .args(["-map", "0:v:0"]);
    let (w, h) = (dims.0 as f64, dims.1 as f64);
    let f = (680. / w).min(460. / h).min(1.);
    let scale = format!(
        "scale={}:{},setsar=1",
        (w * f).round().max(1.),
        (h * f).round().max(1.)
    );
    let vf = if i.hdr() {
        format!("{},{scale}", tone::filter(dir.path(), &i, p)?)
    } else {
        scale
    };
    cmd.args(["-vf", &vf]);
    if gif {
        cmd.args(["-t", "1.2", "-loop", "0"]);
    } else {
        cmd.args(["-frames:v", "1"]);
    }
    cmd.arg(&path);
    rt.encode(&mut cmd, p)?;
    Ok(Frame {
        path,
        dims,
        _dir: dir,
    })
}
