use super::super::plan::MAX_STEPS;
use super::*;
use crate::shelf::Source;
use engine::{Product, Render};
use std::time::SystemTime;

pub(super) struct ResultFile {
    pub path: PathBuf,
    pub before: Info,
    pub after: Info,
    pub note: String,
    pub step: usize,
}
pub(super) struct Report {
    pub source: Source,
    pub files: Vec<ResultFile>,
    pub error: Option<String>,
}
pub(super) fn output(p: &Path) -> bool {
    p.file_stem()
        .is_some_and(|s| s.to_string_lossy().contains(" - ReadyDrop Video "))
}
pub(super) fn validate(steps: &[Step]) -> Result<()> {
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(INVALID.into());
    }
    for (n, s) in steps.iter().enumerate() {
        if let Some(i) = s.from
            && (i >= n || steps[i].tool == Tool::Gif)
        {
            return Err(INVALID.into());
        }
        if s.tool == Tool::Strip && s.metadata.empty() {
            return Err("quick-select-tags".into());
        }
    }
    Ok(())
}
fn leaf(steps: &[Step], n: usize) -> bool {
    !steps.iter().any(|s| s.from == Some(n))
}
fn group_end(steps: &[Step], mut n: usize) -> usize {
    let first = n;
    while let Some(next) = steps.get(n + 1) {
        let current = &steps[n];
        if current.keep
            || next.from != Some(n)
            || steps.iter().filter(|s| s.from == Some(n)).count() != 1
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
            // Strip runs on the rendered container. Keep a leading strip on the
            // private source copy and never carry a pending strip across conversion.
            || steps[first].tool == Tool::Strip
            || (next.tool == Tool::Convert
                && steps[first..=n].iter().any(|s| s.tool == Tool::Strip))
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
fn save(src: &Path, product: &Product, n: usize, p: &Progress) -> Result<PathBuf> {
    let root = src.parent().ok_or(INVALID)?;
    let name = src.file_stem().ok_or(INVALID)?.to_string_lossy();
    let name: String = name.chars().take(48).collect();
    for copy in 1..=9999 {
        p.check()?;
        let suffix = if copy == 1 {
            String::new()
        } else {
            format!(" ({copy})")
        };
        let path = root.join(format!(
            "{name} - ReadyDrop Video {}{suffix}.{}",
            n + 1,
            product.info.container.ext()
        ));
        match fs::hard_link(&product.path, &path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                let tmp = tempfile::NamedTempFile::new_in(root).map_err(io)?;
                engine::copy(
                    &product.path,
                    tmp.reopen().map_err(io)?,
                    product.info.bytes,
                    p,
                )?;
                p.check()?;
                match tmp.persist_noclobber(&path) {
                    Ok(_) => return Ok(path),
                    Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(io(e.error)),
                }
            }
        }
    }
    Err(INVALID.into())
}
fn render(
    rt: &Runtime,
    source: &Source,
    steps: &[Step],
    dir: &Path,
    p: &Progress,
) -> Result<(Info, Vec<Option<Product>>)> {
    validate(steps)?;
    let id = stamp(source)?;
    let initial = rt.probe(&source.path, p)?;
    let mut products: Vec<Option<Product>> = (0..steps.len()).map(|_| None).collect();
    let mut n = 0;
    let mut notes = Vec::new();
    while n < steps.len() {
        let (path, info) = match steps[n].from {
            None => (&source.path, &initial),
            Some(index) => {
                let r = products[index].as_ref().ok_or(INVALID)?;
                (&r.path, &r.info)
            }
        };
        let end = group_end(steps, n);
        p.stage.store((end + 1) as u64, Relaxed);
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
        notes.push(format!("{}–{} {}", n + 1, end + 1, result.note));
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
fn one(rt: &Runtime, source: &Source, steps: &[Step], p: &Progress) -> Result<Vec<ResultFile>> {
    let _guard = permit(p)?;
    let dir = tempfile::tempdir().map_err(io)?;
    let (before, products) = render(rt, source, steps, dir.path(), p)?;
    let mut saved = vec![];
    for (n, r) in products.into_iter().enumerate() {
        if let Some(product) = r
            && (steps[n].keep || leaf(steps, n))
        {
            let path = save(&source.path, &product, n, p)?;
            saved.push(ResultFile {
                path,
                before: before.clone(),
                after: product.info,
                note: product.note,
                step: n + 1,
            });
        }
    }
    Ok(saved)
}
pub(super) fn run(rt: &Runtime, sources: Vec<Source>, steps: &[Step], p: &Progress) -> Vec<Report> {
    sources
        .into_iter()
        .enumerate()
        .map(|(i, source)| {
            p.item.store((i + 1) as u64, Relaxed);
            match one(rt, &source, steps, p) {
                Ok(files) => Report {
                    source,
                    files,
                    error: None,
                },
                Err(e) => Report {
                    source,
                    files: vec![],
                    error: Some(e),
                },
            }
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
        let mut chain = Vec::new();
        let mut index = Some(steps.len() - 1);
        while let Some(n) = index {
            let s = steps.get(n).ok_or(INVALID)?;
            chain.push(s.clone());
            index = s.from;
            if chain.len() > MAX_STEPS {
                return Err(INVALID.into());
            }
        }
        chain.reverse();
        for (n, s) in chain.iter_mut().enumerate() {
            s.from = n.checked_sub(1);
        }
        let (_, mut output) = render(rt, source, &chain, dir.path(), p)?;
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
