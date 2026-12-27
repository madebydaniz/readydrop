use super::*;
use crate::shelf::Source;
use job::{Delivery, Progress};
use std::{ops::Range, sync::atomic::Ordering::Relaxed};

mod detect;
mod docx;
mod markdown;
mod office;
mod output;
pub(super) mod pattern;
mod visual;
use visual::VisualCheck;
#[cfg(test)]
mod tests;
mod xlsx;
pub(super) use detect::{CATEGORIES, CUSTOM, MANUAL};
pub(super) use output::recover;

pub(super) type Flags = [bool; CATEGORIES.len()];
const MAX_FINDINGS: usize = 2048;
const MAX_TEXT: usize = 2 << 20;
pub(super) type Rect = [u32; 4]; // Half-open, oriented source pixels.

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Preferences {
    pub enabled: Flags,
    pub marker: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: [true; 7],
            marker: "[REDACTED]".into(),
        }
    }
}
impl Preferences {
    pub fn valid(&self) -> bool {
        let s = &self.marker;
        !s.trim().is_empty()
            && s.len() <= 128
            && s.chars()
                .all(|c| c.is_alphanumeric() || " []_\u{200c}".contains(c))
    }
}
pub(super) struct Finding {
    pub category: usize,
    pub range: Range<usize>,
    pub boxes: Vec<Rect>,
    pub selected: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct PageSpec {
    points: [f32; 2],
    hash: [u8; 32],
}
impl PageSpec {
    fn new(frame: &ocr::Raster) -> Self {
        Self {
            points: frame.points,
            hash: Sha256::digest(frame.pixels.as_raw()).into(),
        }
    }
    pub fn render(
        self,
        pdf: &mut ocr::Document,
        n: usize,
        p: &Progress,
    ) -> Result<image::RgbaImage> {
        let frame = pdf.raster(n, false, p)?;
        if Self::new(&frame) != self {
            return Err(CHANGED);
        }
        Ok(frame.pixels)
    }
}
pub(super) struct Picture {
    pub page: Option<PageSpec>,
    pub size: [u32; 2],
    check: VisualCheck,
    preview_bytes: usize,
    words: Vec<(Range<usize>, Rect)>,
}
impl Picture {
    pub fn words(&self) -> &[(Range<usize>, Rect)] {
        &self.words
    }
}
fn word_boxes(words: &[(Range<usize>, Rect)], range: &Range<usize>) -> Vec<Rect> {
    let first = words.partition_point(|(word, _)| word.end <= range.start);
    words[first..]
        .iter()
        .take_while(|(word, _)| word.start < range.end)
        .map(|(_, b)| *b)
        .collect()
}
pub(super) struct Review {
    pub stamp: Stamp,
    pub text: String,
    pub picture: Option<Picture>,
    pub word: Option<docx::Index>,
    pub book: Option<xlsx::Index>,
    pub hits: Vec<Finding>,
    pub reviewed: bool,
    pub initial: Option<pattern::Counts>,
    plain: bool,
}

fn transcribe(
    place: ocr::Placement,
    size: [u32; 2],
    text: &mut String,
) -> Result<Vec<(Range<usize>, Rect)>> {
    let [width, _, _, height, _, _] = place.matrix;
    if !width.is_finite() || !height.is_finite() || width < 1. || height < 1. {
        return Err("ocr-layout");
    }
    let point = |v: f32, axis: usize, ceil: bool| {
        let p = v * size[axis] as f32 / [width, height][axis];
        if ceil {
            (p.ceil() as u32 + 2).min(size[axis])
        } else {
            (p as u32).saturating_sub(2)
        }
    };
    let mut spans = Vec::new();
    for row in place.rows {
        if !text.is_empty() {
            text.push('\n')
        }
        for (i, w) in row.into_iter().enumerate() {
            if w.word.trim().is_empty()
                || w.w == 0
                || w.h == 0
                || w.x.checked_add(w.w).is_none_or(|x| x as f32 > width)
                || w.y.checked_add(w.h).is_none_or(|y| y as f32 > height)
            {
                return Err("ocr-layout");
            }
            if i > 0 {
                text.push(' ')
            }
            let start = text.len();
            text.push_str(&w.word);
            let r = [
                point(w.x as f32, 0, false),
                point(height - (w.y + w.h) as f32, 1, false),
                point((w.x + w.w) as f32, 0, true),
                point(height - w.y as f32, 1, true),
            ];
            if r[0] >= r[2] || r[1] >= r[3] {
                return Err("ocr-layout");
            }
            spans.push((start..text.len(), r));
        }
    }
    Ok(spans)
}

// Send the same fit frame to the viewer while the OCR process reads its grayscale input.
fn image_preview(
    pixels: image::DynamicImage,
    edge: u32,
    mut ocr: Option<ocr::Document>,
    p: &Progress,
    show: impl FnOnce(image::RgbaImage) -> Result<()>,
) -> Result<(usize, Option<ocr::Placement>)> {
    let large = pixels.width().max(pixels.height()) > edge;
    let render = move || {
        let frame = if large {
            pixels.thumbnail(edge, edge).into_rgba8()
        } else {
            pixels.into_rgba8()
        };
        let bytes = frame.len();
        p.check()?;
        show(frame)?;
        Ok::<_, &'static str>(bytes)
    };
    if large && let Some(doc) = &mut ocr {
        return std::thread::scope(|scope| {
            let recognition = std::thread::Builder::new()
                .spawn_scoped(scope, || doc.image_words(p))
                .map_err(|_| ocr::FAILED)?;
            let bytes = render()?;
            Ok((bytes, recognition.join().map_err(|_| ocr::FAILED)??))
        });
    }
    Ok((
        render()?,
        ocr.map(|mut doc| doc.image_words(p)).transpose()?.flatten(),
    ))
}

pub(super) enum ScanEvent<F> {
    Pages(usize),
    Preview(usize, F),
    Complete(usize, Result<Box<Review>>),
}

impl Review {
    fn extract(
        path: &Path,
        input: (Stamp, Vec<u8>),
        settings: Option<ocr::Settings>,
        models: Option<&Path>,
        p: &Progress,
        preview: impl FnOnce(image::RgbaImage, [u32; 2]) -> Result<()>,
    ) -> Result<Self> {
        let (stamp, data) = input;
        let mut text = String::new();
        let mut word = None;
        let mut book = None;
        let picture = if workbook_file(path) {
            let (index, source) = xlsx::read(&data, p)?;
            book = Some(index);
            text = source;
            None
        } else if word_file(path) {
            let (index, source) = docx::read(&data, p, false)?;
            word = Some(index);
            text = source;
            None
        } else if Format::sniff(&data).is_some() {
            let picture = pixels::decode(&data)?;
            let size = [picture.pixels.width(), picture.pixels.height()];
            let prepared = settings
                .map(|settings| ocr::Document::from_picture(&picture, settings, models))
                .transpose()?;
            p.check()?;
            let (preview_bytes, placement) =
                image_preview(picture.pixels, 1024, prepared, p, |frame| {
                    preview(frame, size)
                })?;
            let words = match placement {
                Some(place) => transcribe(place, size, &mut text)?,
                None => vec![],
            };
            Some(Picture {
                page: None,
                size,
                check: VisualCheck::new(&text, settings),
                preview_bytes,
                words,
            })
        } else {
            if !text_file(path) {
                return Err(UNSUPPORTED);
            }
            if data.len() > MAX_TEXT {
                return Err(LIMIT);
            }
            text = String::from_utf8(data).map_err(|_| INVALID)?;
            if text.contains('\0') {
                return Err(INVALID);
            }
            None
        };
        Ok(Self {
            stamp,
            text,
            picture,
            word,
            book,
            hits: vec![],
            reviewed: false,
            initial: None,
            plain: plain_file(path),
        })
    }
    fn pdf_page(
        stamp: Stamp,
        frame: ocr::Raster,
        edge: u32,
        settings: Option<ocr::Settings>,
        models: Result<Option<&Path>>,
        p: &Progress,
        preview: impl FnOnce(image::RgbaImage, [u32; 2]) -> Result<()>,
    ) -> Result<Self> {
        let page = Some(PageSpec::new(&frame));
        let size = [frame.pixels.width(), frame.pixels.height()];
        let pixels = image::DynamicImage::ImageRgba8(frame.pixels);
        let prepared = match settings {
            Some(s) if frame.placement.is_none() => {
                Some(ocr::Document::from_gray(pixels.to_luma8(), s, models?)?)
            }
            _ => None,
        };
        let recognition = settings.filter(|_| frame.placement.is_none());
        let (preview_bytes, ocr) =
            image_preview(pixels, edge, prepared, p, |image| preview(image, size))?;
        let mut text = String::new();
        let words = match frame.placement.or(ocr) {
            Some(place) => transcribe(place, size, &mut text)?,
            None => vec![],
        };
        let check = VisualCheck::new(&text, recognition);
        Ok(Self {
            stamp,
            text,
            word: None,
            book: None,
            picture: Some(Picture {
                page,
                size,
                check,
                preview_bytes,
                words,
            }),
            hits: vec![],
            reviewed: false,
            initial: None,
            plain: false,
        })
    }

    fn suggest(&mut self, category: usize, range: Range<usize>) -> Result<()> {
        if self.hits.len() >= MAX_FINDINGS {
            return Err(LIMIT);
        }
        let mut boxes = vec![];
        let mut selected = true;
        if let Some(pic) = &mut self.picture {
            boxes = word_boxes(pic.words(), &range);
            selected = pic.preselect(&range);
            if boxes.is_empty() {
                return Ok(());
            }
        }
        self.hits.push(Finding {
            category,
            range,
            boxes,
            selected,
        });
        Ok(())
    }
    #[cfg(test)]
    fn search(&mut self, phrase: &str) -> Result<usize> {
        pattern::Input::snapshot(self)?
            .find(&phrase.into(), &Default::default())?
            .append(self)
            .map(|c| c.added)
    }
    pub fn mark_selection(&mut self, range: Range<usize>) -> Result<usize> {
        if self.book.as_ref().is_some_and(|b| !b.contains(&range)) {
            return Err("red-sheet-select");
        }
        if self.picture.is_some()
            || self.text.get(range.clone()).is_none_or(|t| {
                t.trim().is_empty() || self.word.is_some() && t.contains(['\n', '\r', '\t'])
            })
        {
            return Err("red-word-select");
        }
        if let Some((id, hit)) = self
            .hits
            .iter_mut()
            .enumerate()
            .find(|(_, h)| h.range == range)
        {
            if !hit.selected {
                hit.selected = true;
                self.invalidate_review();
            }
            return Ok(id);
        }
        let id = self.hits.len();
        self.suggest(CUSTOM, range)?;
        self.invalidate_review();
        Ok(id)
    }
    pub fn manual(&mut self, rect: Rect) -> Result<()> {
        let [w, h] = self.picture.as_ref().ok_or(INVALID)?.size;
        let [x, y, a, b] = rect;
        if x >= a || y >= b || a > w || b > h {
            return Err(INVALID);
        }
        if self.hits.len() >= MAX_FINDINGS {
            return Err(LIMIT);
        }
        self.invalidate_review();
        self.hits.push(Finding {
            category: MANUAL,
            range: 0..0,
            boxes: vec![rect],
            selected: true,
        });
        Ok(())
    }
    pub fn selected(&self) -> usize {
        self.hits.iter().filter(|h| h.selected).count()
    }
    fn ranges(&self) -> Vec<Range<usize>> {
        merged(
            self.hits
                .iter()
                .filter(|h| h.selected)
                .map(|h| h.range.clone()),
        )
    }
    pub fn after(&self, marker: &str) -> String {
        if self.word.is_some() || self.book.is_some() || self.plain {
            replace_text(&self.text, self.ranges(), marker)
        } else {
            markdown::replace(&self.text, self.ranges(), marker)
        }
    }
}

fn replace_text(text: &str, ranges: Vec<Range<usize>>, marker: &str) -> String {
    let mut out = String::new();
    let mut pos = 0;
    for r in ranges {
        out.push_str(&text[pos..r.start]);
        out.push_str(marker);
        pos = r.end;
    }
    out.push_str(&text[pos..]);
    out
}

pub(super) fn merged(ranges: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut ranges: Vec<_> = ranges.collect();
    ranges.sort_unstable_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in ranges {
        if let Some(last) = merged.last_mut()
            && last.end > r.start
        {
            last.end = last.end.max(r.end)
        } else {
            merged.push(r)
        }
    }
    merged
}

pub(crate) fn text_source(path: &Path) -> bool {
    text_file(path) || word_file(path) || workbook_file(path)
}

pub(crate) fn workbook_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("xlsx"))
}

pub(crate) fn word_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("docx") || s.eq_ignore_ascii_case("docm"))
}

pub(super) fn plain_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
}

pub(crate) fn text_file(path: &Path) -> bool {
    plain_file(path)
        || path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
}

pub(super) struct Entry {
    pub source: Source,
    pub pages: Vec<Option<Review>>,
    pub pdf: bool,
    pub error: Option<&'static str>,
    pub output: Option<(PathBuf, u64)>,
}

pub(super) struct Batch {
    pub files: Vec<Entry>,
    pub preferences: Preferences,
    pub settings: ocr::Settings,
    pub query: pattern::Query,
    pub results: PathBuf,
    pub destination: Delivery,
}

impl Review {
    fn memory(&self) -> usize {
        self.text.len()
            + self.book.as_ref().map_or(0, xlsx::Index::memory)
            + self.word.as_ref().map_or(0, docx::Index::memory)
            + self
                .hits
                .iter()
                .map(|h| std::mem::size_of::<Finding>() + h.boxes.len() * 16)
                .sum::<usize>()
            + self
                .picture
                .as_ref()
                .map_or(0, |pic| pic.preview_bytes + pic.words.len() * 32)
    }
}

impl Entry {
    pub fn pending(&self) -> bool {
        self.pages.iter().any(Option::is_none)
    }
    pub fn reviewed(&self) -> bool {
        self.pages
            .iter()
            .all(|d| d.as_ref().is_some_and(Review::confirmed))
    }
    pub fn selected(&self) -> usize {
        self.pages.iter().flatten().map(Review::selected).sum()
    }
    pub fn ready(&self) -> bool {
        self.output.is_none() && self.reviewed() && self.selected() > 0
    }
    pub fn set_count(&mut self, count: usize) {
        self.pdf = true;
        self.pages.resize_with(count, || None);
    }
    pub(super) fn invalidate(&mut self, error: &'static str) {
        self.error = Some(error);
        self.pages = vec![None];
        self.pdf = false;
    }
    pub fn scanned(&mut self, n: usize, result: Result<Box<Review>>) {
        match result {
            Ok(doc) => {
                self.pages[n] = Some(*doc);
                self.error = None;
            }
            Err(err) => self.invalidate(err),
        }
    }
}

struct Pending {
    id: usize,
    source: Source,
    next: usize,
    stamp: Option<Stamp>,
}

// Snapshot only pending inputs. Completed reviews stay with the editor during scanning.
pub(super) struct Scan {
    pending: Vec<Pending>,
    enabled: Flags,
    settings: ocr::Settings,
    query: pattern::Query,
    budget: usize,
    completed: usize,
}

impl Scan {
    pub fn run(
        mut self,
        p: &Progress,
        models: Result<Option<&Path>>,
        mut ready: impl FnMut(usize, ScanEvent<(image::RgbaImage, [u32; 2])>),
    ) {
        let read = self.enabled.contains(&true) || !self.query.empty();
        let settings = read.then_some(self.settings);
        for (
            n,
            Pending {
                id: i,
                source,
                next,
                stamp: previous,
            },
        ) in self.pending.into_iter().enumerate()
        {
            if p.check().is_err() {
                break;
            }
            p.file.store(i + 1, Relaxed);
            p.page.store(0, Relaxed);
            p.pages.store(0, Relaxed);
            let mut page = next;
            let result = (|| -> Result<()> {
                let path = &source.path;
                let text_input = text_source(path);
                let (stamp, data) = {
                    let _lock = p.acquire(read && !text_input)?;
                    Stamp::read(path, source.reference.identity().as_ref())
                        .map_err(|e| if previous.is_some() { CHANGED } else { e })?
                };
                if previous.is_some_and(|s| s != stamp) {
                    return Err(CHANGED);
                }
                let pdf = !word_file(path) && !workbook_file(path) && is_pdf(&data);
                let mut input = Some(data);
                let mut document = if pdf {
                    let _lock = p.acquire(true)?;
                    let bytes = input.take().unwrap();
                    let count = pdf::raster::count(&bytes)?;
                    ready(i, ScanEvent::Pages(count));
                    Some(ocr::Document::for_redaction(&bytes, count)?)
                } else {
                    None
                };
                let count = document.as_ref().map_or(1, |d| d.count);
                p.pages.store(count, Relaxed);
                // Reserve part of the batch budget for text and subsequent files.
                if count <= next {
                    return Err(CHANGED);
                }
                let edge = ((self.budget / (count - next) / 8) as f64)
                    .sqrt()
                    .min(1024.) as u32;
                while page < count {
                    let _lock = p.acquire(pdf || read && !text_input)?;
                    p.page.store(page + 1, Relaxed);
                    let preview = |image: image::RgbaImage, size| {
                        if image.len() > self.budget {
                            return Err(LIMIT);
                        }
                        ready(i, ScanEvent::Preview(page, (image, size)));
                        Ok(())
                    };
                    let mut doc = if let Some(pdf) = &mut document {
                        if edge < 64 {
                            return Err(LIMIT);
                        }
                        let frame = pdf.raster(page, read && !self.settings.force, p)?;
                        Review::pdf_page(stamp.clone(), frame, edge, settings, models, p, preview)?
                    } else {
                        Review::extract(
                            path,
                            (stamp.clone(), input.take().ok_or(INVALID)?),
                            settings,
                            if read && !text_input { models? } else { None },
                            p,
                            preview,
                        )?
                    };
                    if let Some(book) = &doc.book {
                        for unit in book.units() {
                            for (id, r) in detect::find(&doc.text[unit.clone()], self.enabled, p)? {
                                doc.suggest(id, unit.start + r.start..unit.start + r.end)?;
                            }
                        }
                    } else {
                        for (id, r) in detect::find(&doc.text, self.enabled, p)? {
                            if doc.word.is_none()
                                || !doc.text[r.clone()].contains(['\n', '\r', '\t'])
                            {
                                doc.suggest(id, r)?
                            }
                        }
                    }
                    if !self.query.empty() {
                        let found = pattern::Input::snapshot(&doc)?.find(&self.query, &p.cancel)?;
                        doc.initial = Some(found.append(&mut doc)?);
                    }
                    doc.hits.sort_by_key(|h| h.category);
                    self.budget = self.budget.checked_sub(doc.memory()).ok_or(LIMIT)?;
                    p.check()?;
                    ready(i, ScanEvent::Complete(page, Ok(Box::new(doc))));
                    page += 1;
                }
                Ok(())
            })();
            if result.is_err() && p.check().is_err() {
                break;
            }
            if let Err(e) = result {
                ready(i, ScanEvent::Complete(page, Err(e)))
            }
            p.done.store(self.completed + n + 1, Relaxed);
        }
    }
}

impl Batch {
    pub fn new(
        sources: Vec<Source>,
        preferences: Preferences,
        settings: ocr::Settings,
        query: String,
        results: PathBuf,
        destination: Delivery,
    ) -> Self {
        Self {
            files: sources
                .into_iter()
                .map(|source| Entry {
                    source,
                    pages: vec![None],
                    pdf: false,
                    error: None,
                    output: None,
                })
                .collect(),
            preferences,
            settings,
            query: pattern::Query::Plain(query),
            results,
            destination,
        }
    }
    pub fn scanner(&self, only: Option<usize>) -> Scan {
        let pending: Vec<_> = self
            .files
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                e.output.is_none() && e.pending() && only.map_or(e.error.is_none(), |n| n == *i)
            })
            .map(|(i, e)| Pending {
                id: i,
                source: e.source.clone(),
                next: e.pages.iter().position(Option::is_none).unwrap(),
                stamp: e.pages[0].as_ref().map(|d| d.stamp.clone()),
            })
            .collect();
        let used = self
            .files
            .iter()
            .flat_map(|e| e.pages.iter().flatten())
            .map(Review::memory)
            .sum();
        Scan {
            completed: self.files.len() - pending.len(),
            pending,
            enabled: self.preferences.enabled,
            settings: self.settings,
            query: self.query.clone(),
            budget: (96usize << 20).saturating_sub(used),
        }
    }
    pub fn can_apply(&self) -> bool {
        self.preferences.valid()
            && self
                .files
                .iter()
                .all(|e| e.output.is_some() || e.reviewed() || (e.error.is_some() && e.pending()))
            && self.files.iter().any(Entry::ready)
    }
    pub fn apply(&mut self, p: &Progress) {
        if !self.can_apply() {
            return;
        }
        for (i, e) in self.files.iter_mut().enumerate() {
            if p.check().is_err() {
                break;
            }
            p.file.store(i + 1, Relaxed);
            if e.ready() {
                match output::save(
                    e,
                    &self.preferences.marker,
                    &self.destination,
                    &self.results,
                    p,
                ) {
                    Ok(file) => {
                        e.output = Some(file);
                        e.error = None
                    }
                    Err(CHANGED) => e.invalidate(CHANGED),
                    Err(err) => e.error = Some(err),
                }
            }
            p.done.store(i + 1, Relaxed);
        }
    }
}
