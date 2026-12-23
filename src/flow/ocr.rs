use super::*;
use job::{Progress, STOP};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) const RUNTIME: &str = "ocr-runtime";
pub(super) const FAILED: &str = "ocr-failed";
const MAX_TEXT: usize = 8 << 20;
pub(crate) mod models;
use models::Languages;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) struct Settings {
    pub languages: Languages,
    pub force: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            languages: Languages::preferred("en"),
            force: false,
        }
    }
}
#[derive(Clone, Copy, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Status {
    Native,
    Ocr,
    Blank,
    Empty,
}
#[derive(Deserialize)]
struct PageText {
    status: Status,
    text: String,
    quality: Option<Quality>,
    placement: Option<Placement>,
}

#[derive(Deserialize)]
pub(super) struct Placement {
    pub matrix: [f32; 6],
    pub rows: Vec<Vec<Word>>,
}
#[derive(Deserialize)]
pub(super) struct Word {
    pub word: String,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub native: bool,
}
#[derive(Deserialize)]
struct Quality {
    confidence: u8,
    coverage: u8,
}
impl Quality {
    fn score(&self) -> u16 {
        u16::from(self.confidence) + u16::from(self.coverage)
    }
}
impl PageText {
    fn needs_retry(&self) -> bool {
        self.status == Status::Empty
            || self
                .quality
                .as_ref()
                .is_some_and(|q| q.coverage < 90 || q.confidence < 90)
    }
    fn improves(&self, first: &Self) -> bool {
        self.quality.as_ref().is_some_and(|q| {
            q.confidence >= 55
                && q.coverage > 0
                && first
                    .quality
                    .as_ref()
                    .is_none_or(|old| q.score() >= old.score() + 2)
        })
    }
}
#[derive(Hash, Eq, PartialEq)]
struct Key {
    step: Uuid,
    input: Input,
    hash: [u8; 32],
    settings: Settings,
    page: usize,
}
#[derive(Default)]
pub(super) struct Cache {
    #[cfg(test)]
    attempts: Vec<usize>,
    #[cfg(test)]
    fail_once: Option<usize>,
    entries: HashMap<Key, PageText>,
    bytes: usize,
}
#[derive(Default)]
pub(super) struct ResultText {
    pub cache: Cache,
    pub preview: Option<String>,
    pub blank: usize,
    pub empty: usize,
    pub recognized: usize,
    pub native: usize,
}
pub(super) struct Document {
    input: File,
    scaled: Option<image::GrayImage>,
    w: u32,
    h: u32,
    count: usize,
    root: PathBuf,
    langs: String,
    models: PathBuf,
}

fn runtime() -> Result<PathBuf> {
    #[cfg(not(test))]
    let dir = std::env::current_exe()
        .map_err(|_| RUNTIME)?
        .parent()
        .ok_or(RUNTIME)?
        .to_owned();
    #[cfg(test)]
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug");
    let local = dir.join("ocr-runtime");
    if local.is_dir() {
        return Ok(local);
    }
    #[cfg(target_os = "macos")]
    if let Some(contents) = dir.parent().filter(|p| p.ends_with("Contents")) {
        return Ok(contents.join("Resources/ocr-runtime"));
    }
    Err(RUNTIME)
}
fn binary() -> &'static str {
    if cfg!(windows) { "node.exe" } else { "node" }
}
impl Document {
    pub fn open(
        data: &[u8],
        kind: Kind,
        settings: Settings,
        models: Option<&Path>,
    ) -> Result<Self> {
        let root = runtime()?;
        #[cfg(test)]
        let models = Some(models.unwrap_or(&root));
        let dir = models.ok_or("ocr-language-missing")?.to_owned();
        Self::at(root, dir, data, kind, settings)
    }
    fn at(
        root: PathBuf,
        models: PathBuf,
        data: &[u8],
        kind: Kind,
        settings: Settings,
    ) -> Result<Self> {
        let languages: Vec<_> = settings.languages.ids().collect();
        if !root.join(binary()).is_file() {
            return Err(RUNTIME);
        }
        if languages.is_empty()
            || languages
                .iter()
                .any(|name| !models.join(format!("{name}.traineddata")).is_file())
        {
            return Err("ocr-language-missing");
        }
        let mut input = tempfile::tempfile().map_err(|_| FAILED)?;
        let mut scaled = None;
        let (w, h) = match kind {
            Kind::Image(..) => {
                let picture = pixels::decode(data)?;
                let gray = image::DynamicImage::ImageRgb8(picture.flatten(false)).into_luma8();
                let (w, h) = gray.dimensions();
                // On large printed Persian glyphs the line segmenter can miss whole lines.
                if settings.languages.contains("fas") && w * h <= 2_000_000 && w.min(h) >= 100 {
                    scaled = Some(image::imageops::resize(
                        &gray,
                        w * 3 / 5,
                        h * 3 / 5,
                        image::imageops::FilterType::CatmullRom,
                    ));
                }
                input.write_all(&gray).map_err(|_| FAILED)?;
                (w, h)
            }
            Kind::Pdf(_) | Kind::ReadPdf(_) => {
                input.write_all(data).map_err(|_| FAILED)?;
                (0, 0)
            }
            Kind::Text => return Err(UNSUPPORTED),
        };
        Ok(Self {
            input,
            scaled,
            w,
            h,
            count: kind.pages(),
            root,
            langs: languages.join("+"),
            models,
        })
    }
    fn process(&mut self, n: usize, force: bool, layer: bool, p: &Progress) -> Result<PageText> {
        let started = Instant::now();
        let first = self.at_scale(n, force, layer, p, started)?;
        if let Some(gray) = self.scaled.take()
            && first.needs_retry()
        {
            self.input.set_len(0).map_err(|_| FAILED)?;
            self.input.rewind().map_err(|_| FAILED)?;
            self.input.write_all(&gray).map_err(|_| FAILED)?;
            (self.w, self.h) = gray.dimensions();
            let second = self.at_scale(n, force, layer, p, started)?;
            if second.improves(&first) {
                return Ok(second);
            }
        }
        Ok(first)
    }
    fn at_scale(
        &mut self,
        n: usize,
        force: bool,
        layer: bool,
        p: &Progress,
        started: Instant,
    ) -> Result<PageText> {
        p.check()?;
        self.input.rewind().map_err(|_| FAILED)?;
        let mut output = tempfile::tempfile().map_err(|_| FAILED)?;
        let mut cmd = Command::new(self.root.join(binary()));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .current_dir(&self.root)
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .env_remove("NODE_V8_COVERAGE")
            .arg(format!("--allow-fs-read={}", self.models.display()))
            .args([
                "--permission",
                "--allow-fs-read=.",
                "--max-old-space-size=160",
                "--wasm-max-mem-pages=6144",
                "-e",
                concat!(
                    include_str!("ocr/layout.cjs"),
                    "\n",
                    include_str!("ocr/geometry.cjs"),
                    "\n",
                    include_str!("ocr/page.cjs")
                ),
                "--",
                &self.langs,
                if force { "1" } else { "0" },
            ])
            .args([n, self.count, self.w as usize, self.h as usize].map(|v| v.to_string()))
            .arg(if layer { "layer" } else { "text" })
            .arg(&self.models)
            .stdin(self.input.try_clone().map_err(|_| FAILED)?)
            .stdout(output.try_clone().map_err(|_| FAILED)?)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| RUNTIME)?;
        loop {
            let error = match child.try_wait() {
                Ok(Some(status)) => match status.code() {
                    Some(0) => break,
                    Some(21) => return Err(LIMIT),
                    Some(24) => return Err("ocr-layout"),
                    Some(22) => return Err("ocr-language-missing"),
                    _ => return Err(FAILED),
                },
                Err(_) => FAILED,
                Ok(None) if p.check().is_err() => STOP,
                Ok(None) if started.elapsed() > Duration::from_secs(60) => "ocr-timeout",
                Ok(None) => {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
            };
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        p.check()?;
        output.rewind().map_err(|_| FAILED)?;
        serde_json::from_reader(output.take(4 << 20)).map_err(|_| FAILED)
    }
}

pub(super) struct Section {
    pub step: Uuid,
    pub input: Input,
    pub hash: [u8; 32],
    pub settings: Settings,
}
impl ResultText {
    fn recognize(
        &mut self,
        doc: &mut Document,
        source: &Section,
        n: usize,
        p: &Progress,
        layer: bool,
    ) -> Result<&PageText> {
        let key = Key {
            step: source.step,
            input: source.input,
            hash: source.hash,
            settings: source.settings,
            page: n,
        };
        let entry = self.cache.entries.entry(key);
        let page = match entry {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                #[cfg(test)]
                {
                    self.cache.attempts.push(n);
                    if self.cache.fail_once == Some(n) {
                        self.cache.fail_once = None;
                        return Err(FAILED);
                    }
                }
                let result = doc.process(n, source.settings.force, layer, p)?;
                let placements = result.placement.as_ref().map_or(0, |layout| {
                    layout
                        .rows
                        .iter()
                        .map(|row| {
                            row.len() * std::mem::size_of::<Word>()
                                + row.iter().map(|w| w.word.len()).sum::<usize>()
                        })
                        .sum::<usize>()
                });
                if result.text.len() + placements + self.cache.bytes > MAX_TEXT {
                    return Err(LIMIT);
                }
                self.cache.bytes += result.text.len() + placements;
                e.insert(result)
            }
        };
        match page.status {
            Status::Blank => self.blank += 1,
            Status::Empty => self.empty += 1,
            Status::Native => self.native += 1,
            Status::Ocr => self.recognized += 1,
        }
        Ok(page)
    }
    pub fn layer(
        &mut self,
        doc: &mut Document,
        source: &Section,
        n: usize,
        p: &Progress,
    ) -> Result<Option<&Placement>> {
        let page = self.recognize(doc, source, n, p, true)?;
        match page.status {
            Status::Blank | Status::Native => Ok(None),
            Status::Empty => Err("ocr-empty"),
            Status::Ocr => page.placement.as_ref().map(Some).ok_or("ocr-layout"),
        }
    }
    pub fn page(
        &mut self,
        doc: &mut Document,
        source: &Section,
        n: usize,
        p: &Progress,
    ) -> Result<&str> {
        let page = self.recognize(doc, source, n, p, false)?;
        Ok(match page.status {
            Status::Blank => "[Blank page]",
            Status::Empty => "[No text found]",
            _ => &page.text,
        })
    }
}

#[cfg(test)]
mod tests;
