use super::super::job::{self, Delivery};
use super::*;
use crate::shelf::Source;
use engine::{Product, Render};
use std::time::SystemTime;

pub(super) struct ResultFile {
    pub path: PathBuf,
    pub before: Info,
    pub after: Info,
    pub note: String,
    pub key: Input,
}
pub(super) struct Report {
    pub source: Source,
    pub files: Vec<ResultFile>,
    pub previous: usize,
    pub error: Option<String>,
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
pub(super) fn save(
    src: &Path,
    product: &Product,
    n: usize,
    p: &Progress,
    delivery: &Delivery,
) -> Result<PathBuf> {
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
    let tmp = tempfile::NamedTempFile::new_in(root).map_err(|_| error)?;
    engine::copy(
        &product.path,
        tmp.reopen().map_err(io)?,
        product.info.bytes,
        p,
    )?;
    job::publish_new(tmp, &path, || p.check().map_err(|_| CANCEL), error).map_err(str::to_owned)
}
fn render(
    rt: &Runtime,
    task: &Task,
    dir: &Path,
    p: &Progress,
) -> Result<(Info, Vec<Option<Product>>)> {
    let source = &task.source;
    let steps = &task.steps;
    let id = stamp(source)?;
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
                "video-no-win|{} B → {} B",
                info.bytes, result.info.bytes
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
    mut publish: impl FnMut(&Product, usize) -> Result<PathBuf>,
) -> Result<()> {
    let _guard = permit(p)?;
    let dir = tempfile::tempdir().map_err(io)?;
    let (before, products) = render(rt, task, dir.path(), p)?;
    for (link, product) in task.links.iter().zip(products) {
        if !link.publish || report.files.iter().any(|f| f.key == link.key) {
            continue;
        }
        p.check()?;
        let product = product.ok_or(INVALID)?;
        let path = publish(&product, link.stage)?;
        report.files.push(ResultFile {
            key: link.key,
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
    execute(rt, tasks, p, prior, |src, product, n| {
        save(src, product, n, p, delivery)
    })
}

pub(super) fn execute(
    rt: &Runtime,
    tasks: Vec<Task>,
    p: &Progress,
    prior: Vec<Report>,
    mut publish: impl FnMut(&Path, &Product, usize) -> Result<PathBuf>,
) -> Vec<Report> {
    let mut previous: std::collections::HashMap<_, _> = prior
        .into_iter()
        .map(|r| (r.source.path.clone(), r))
        .collect();
    tasks
        .into_iter()
        .enumerate()
        .map(|(i, task)| {
            p.item.store((i + 1) as u64, Relaxed);
            let mut report = match previous.remove(&task.source.path) {
                Some(mut r) => {
                    r.previous = r.files.len();
                    if r.error.is_none() {
                        return r;
                    }
                    r
                }
                None => Report {
                    source: task.source.clone(),
                    files: vec![],
                    previous: 0,
                    error: None,
                },
            };
            report.error = one(rt, &task, p, &mut report, |product, n| {
                publish(&task.source.path, product, n)
            })
            .err();
            report
        })
        .collect()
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
        let (_, mut output) = render(rt, &task, dir.path(), p)?;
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
