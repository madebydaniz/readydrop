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

fn page_script(output_mode: &str) -> String {
    // Only include the selected output adapter. Windows limits the entire command line.
    let adapter = match output_mode {
        "docx" => include_str!("ocr/word.cjs"),
        mode if mode.starts_with("redact-") => include_str!("ocr/redact.cjs"),
        _ => "",
    };
    [
        include_str!("ocr/layout.cjs"),
        include_str!("ocr/geometry.cjs"),
        include_str!("ocr/rtl.cjs"),
        include_str!("ocr/markdown.cjs"),
        adapter,
        include_str!("ocr/page.cjs"),
    ]
    // Keep statement boundaries. Worker literals must stay on one line.
    .into_iter()
    .flat_map(str::lines)
    .map(str::trim_start)
    .filter(|line| !line.starts_with("//"))
    .collect::<Vec<_>>()
    .join("\n")
}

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
    #[serde(default)]
    graphics: bool,
    #[serde(default)]
    skipped: bool,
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
    pub(super) count: usize,
    root: PathBuf,
    langs: String,
    models: PathBuf,
}

fn runtime() -> Result<PathBuf> {
    let dir = resource_dir()?;
    crate::platform::resources::checked(
        &dir,
        &[
            (binary(), true),
            ("tesseract-core-simd-lstm.cjs", false),
            ("tesseract-core-simd-lstm.wasm", false),
            ("pdfium.cjs", false),
            ("pdfium.wasm", false),
        ],
    )
    .then_some(dir)
    .ok_or(RUNTIME)
}

fn resource_dir() -> Result<PathBuf> {
    crate::platform::resources::root()
        .map(|dir| dir.join("ocr-runtime"))
        .filter(|dir| dir.is_dir())
        .ok_or(RUNTIME)
}
fn binary() -> &'static str {
    if cfg!(windows) { "node.exe" } else { "node" }
}
pub(super) struct Raster {
    pub points: [f32; 2],
    pub pixels: image::RgbaImage,
    pub placement: Option<Placement>,
}

enum PageInput<'a> {
    Encoded(&'a [u8], Kind),
    Gray(image::GrayImage),
}

impl Document {
    pub fn open(
        data: &[u8],
        kind: Kind,
        settings: Settings,
        models: Option<&Path>,
    ) -> Result<Self> {
        let (root, dir) = Self::directories(models)?;
        Self::at(root, dir, data, kind, settings)
    }

    pub(super) fn from_picture(
        picture: &pixels::Picture,
        settings: Settings,
        models: Option<&Path>,
    ) -> Result<Self> {
        Self::from_gray(
            image::DynamicImage::ImageRgb8(picture.flatten(false)).into_luma8(),
            settings,
            models,
        )
    }
    pub(super) fn from_gray(
        gray: image::GrayImage,
        settings: Settings,
        models: Option<&Path>,
    ) -> Result<Self> {
        let (root, dir) = Self::directories(models)?;
        Self::prepare(root, dir, PageInput::Gray(gray), Some(settings))
    }

    fn directories(models: Option<&Path>) -> Result<(PathBuf, PathBuf)> {
        let root = runtime()?;
        #[cfg(test)]
        let models = Some(models.unwrap_or(&root));
        let dir = models.ok_or("ocr-language-missing")?.to_owned();
        Ok((root, dir))
    }
    fn at(
        root: PathBuf,
        models: PathBuf,
        data: &[u8],
        kind: Kind,
        settings: Settings,
    ) -> Result<Self> {
        Self::prepare(root, models, PageInput::Encoded(data, kind), Some(settings))
    }
    fn prepare(
        root: PathBuf,
        models: PathBuf,
        source: PageInput<'_>,
        ocr: Option<Settings>,
    ) -> Result<Self> {
        let settings = ocr.unwrap_or_default();
        // Node resolves CJS imports through junctions before checking read permissions.
        let root = dunce::canonicalize(root).map_err(|_| RUNTIME)?;
        let models = dunce::canonicalize(models).map_err(|_| "ocr-language-missing")?;
        let languages: Vec<_> = settings.languages.ids().collect();
        if !root.join(binary()).is_file() {
            return Err(RUNTIME);
        }
        if ocr.is_some()
            && (languages.is_empty()
                || languages
                    .iter()
                    .any(|name| !models.join(format!("{name}.traineddata")).is_file()))
        {
            return Err("ocr-language-missing");
        }
        let mut input = tempfile::tempfile().map_err(|_| FAILED)?;
        let mut scaled = None;
        let (gray, count) = match source {
            PageInput::Gray(pic) => (Some(pic), 1),
            PageInput::Encoded(data, Kind::Image(..)) => {
                let pic = pixels::decode(data)?;
                (
                    Some(image::DynamicImage::ImageRgb8(pic.flatten(false)).into_luma8()),
                    1,
                )
            }
            PageInput::Encoded(data, Kind::Pdf(n) | Kind::ReadPdf(n)) => {
                input.write_all(data).map_err(|_| FAILED)?;
                (None, n)
            }
            PageInput::Encoded(_, _) => return Err(UNSUPPORTED),
        };
        let (w, h) = if let Some(gray) = gray {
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
        } else {
            (0, 0)
        };
        Ok(Self {
            input,
            scaled,
            w,
            h,
            count,
            root,
            langs: languages.join("+"),
            models,
        })
    }
    fn process(&mut self, n: usize, force: bool, mode: &str, p: &Progress) -> Result<PageText> {
        let started = Instant::now();
        let first = self.render(n, force, mode, p, started)?;
        if let Some(gray) = self.scaled.take()
            && first.needs_retry()
        {
            self.input.set_len(0).map_err(|_| FAILED)?;
            self.input.rewind().map_err(|_| FAILED)?;
            self.input.write_all(&gray).map_err(|_| FAILED)?;
            (self.w, self.h) = gray.dimensions();
            let second = self.render(n, force, mode, p, started)?;
            if second.improves(&first) {
                return Ok(second);
            }
        }
        Ok(first)
    }
    pub(super) fn image_words(&mut self, p: &Progress) -> Result<Option<Placement>> {
        let page = self.process(0, true, "regions", p)?;
        match page.status {
            Status::Blank | Status::Empty => Ok(None),
            Status::Ocr => page.placement.map(Some).ok_or("ocr-layout"),
            Status::Native => Err(INVALID),
        }
    }
    pub(super) fn for_markdown(
        data: &[u8],
        kind: Kind,
        o: Options,
        models: Option<&Path>,
    ) -> Result<Self> {
        if o.markdown.mode != markdown::Mode::Off {
            return Self::open(data, kind, o.ocr, models);
        }
        let root = runtime()?;
        Self::prepare(root.clone(), root, PageInput::Encoded(data, kind), None)
    }
    pub(super) fn markdown(
        &mut self,
        n: usize,
        mode: markdown::Mode,
        p: &Progress,
    ) -> Result<(String, bool, bool, bool)> {
        let output = if mode == markdown::Mode::Off {
            "markdown-off"
        } else {
            "markdown"
        };
        let page = self.render(n, mode == markdown::Mode::Force, output, p, Instant::now())?;
        Ok((
            page.text,
            page.status == Status::Ocr,
            page.skipped || page.status == Status::Empty,
            page.graphics,
        ))
    }
    fn render(
        &mut self,
        n: usize,
        force: bool,
        output_mode: &str,
        p: &Progress,
        started: Instant,
    ) -> Result<PageText> {
        let output = self.execute(n, force, output_mode, p, started)?;
        serde_json::from_reader(output.take(4 << 20)).map_err(|_| FAILED)
    }

    pub(super) fn for_redaction(data: &[u8], count: usize) -> Result<Self> {
        let root = runtime()?;
        Self::prepare(
            root.clone(),
            root,
            PageInput::Encoded(data, Kind::Pdf(count)),
            None,
        )
    }

    pub(super) fn raster(&mut self, n: usize, native: bool, p: &Progress) -> Result<Raster> {
        #[derive(Deserialize)]
        struct Header {
            points: [f32; 2],
            size: [u32; 2],
            placement: Option<Placement>,
        }
        let mode = if native {
            "redact-native"
        } else {
            "redact-render"
        };
        let mut file = self.execute(n, false, mode, p, Instant::now())?;
        let mut len = [0; 4];
        file.read_exact(&mut len).map_err(|_| FAILED)?;
        let len = u32::from_le_bytes(len);
        if len > 4 << 20 {
            return Err(LIMIT);
        }
        let Header {
            points,
            size: [w, h],
            placement,
        } = serde_json::from_reader((&mut file).take(len as u64)).map_err(|_| FAILED)?;
        if w == 0
            || h == 0
            || w as u64 * h as u64 > 12_000_000
            || points.iter().any(|v| !v.is_finite() || *v <= 0.)
        {
            return Err(LIMIT);
        }
        let mut pixels = image::RgbaImage::new(w, h);
        file.read_exact(&mut pixels).map_err(|_| FAILED)?;
        Ok(Raster {
            points,
            pixels,
            placement,
        })
    }

    pub(super) fn editable_page(&mut self, n: usize, p: &Progress) -> Result<File> {
        self.execute(n, false, "docx", p, Instant::now())
    }
    fn execute(
        &mut self,
        n: usize,
        force: bool,
        output_mode: &str,
        p: &Progress,
        started: Instant,
    ) -> Result<File> {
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
                &page_script(output_mode),
                "--",
                &self.langs,
                if force { "1" } else { "0" },
            ])
            .args([n, self.count, self.w as usize, self.h as usize].map(|v| v.to_string()))
            .arg(output_mode)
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
                    Some(25) => return Err("md-overlap"),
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
        Ok(output)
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
                let result = doc.process(
                    n,
                    source.settings.force,
                    if layer { "layer" } else { "text" },
                    p,
                )?;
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
