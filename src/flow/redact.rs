use super::*;
use crate::shelf::Source;
use job::{Delivery, Progress};
use std::{ops::Range, sync::atomic::Ordering::Relaxed};

mod detect;
mod markdown;
mod output;
#[cfg(test)]
mod tests;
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

pub(super) struct Picture {
    pub size: [u32; 2],
    preview_bytes: usize,
    words: Vec<(Range<usize>, Rect)>,
}
pub(super) struct Review {
    pub stamp: Stamp,
    pub text: String,
    pub picture: Option<Picture>,
    pub hits: Vec<Finding>,
    pub reviewed: bool,
}

fn transcribe(
    place: ocr::Placement,
    size: [u32; 2],
    text: &mut String,
) -> Result<Vec<(Range<usize>, Rect)>> {
    let [width, _, _, height, _, _] = place.matrix;
    if width < 1. || height < 1. {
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
    mut ocr: Option<ocr::Document>,
    p: &Progress,
    show: impl FnOnce(image::RgbaImage) -> Result<()>,
) -> Result<(usize, Option<ocr::Placement>)> {
    let large = pixels.width().max(pixels.height()) > 1024;
    let render = move || {
        let frame = if large {
            pixels.thumbnail(1024, 1024).into_rgba8()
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
    Preview(F),
    Complete(Result<Review>),
}

impl Review {
    fn extract(
        source: &Source,
        settings: Option<ocr::Settings>,
        models: Option<&Path>,
        p: &Progress,
        preview: impl FnOnce(image::RgbaImage, [u32; 2]) -> Result<()>,
    ) -> Result<Self> {
        let path = &source.path;
        let (stamp, data) = Stamp::read(path, source.reference.identity().as_ref())?;
        let mut text = String::new();
        let picture = if Format::sniff(&data).is_some() {
            let picture = pixels::decode(&data)?;
            let size = [picture.pixels.width(), picture.pixels.height()];
            let prepared = settings
                .map(|settings| ocr::Document::from_picture(&picture, settings, models))
                .transpose()?;
            p.check()?;
            let (preview_bytes, placement) =
                image_preview(picture.pixels, prepared, p, |frame| preview(frame, size))?;
            let words = match placement {
                Some(place) => transcribe(place, size, &mut text)?,
                None => vec![],
            };
            Some(Picture {
                size,
                preview_bytes,
                words,
            })
        } else {
            if !markdown_file(path) {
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
            hits: vec![],
            reviewed: false,
        })
    }
    fn suggest(&mut self, category: usize, range: Range<usize>) -> Result<()> {
        if self.hits.len() >= MAX_FINDINGS {
            return Err(LIMIT);
        }
        let mut boxes = vec![];
        if let Some(pic) = &self.picture {
            let first = pic
                .words
                .partition_point(|(word, _)| word.end <= range.start);
            boxes.extend(
                pic.words[first..]
                    .iter()
                    .take_while(|(word, _)| word.start < range.end)
                    .map(|(_, b)| *b),
            );
            if boxes.is_empty() {
                return Ok(());
            }
        }
        self.hits.push(Finding {
            category,
            range,
            boxes,
            selected: true,
        });
        Ok(())
    }
    pub fn search(&mut self, phrase: &str) -> Result<usize> {
        if phrase.trim().is_empty() {
            return Ok(0);
        }
        let remaining = MAX_FINDINGS - self.hits.len();
        let known: std::collections::HashSet<_> =
            self.hits.iter().map(|h| h.range.clone()).collect();
        let matches: Vec<_> = self
            .text
            .match_indices(phrase)
            .map(|(i, _)| i..i + phrase.len())
            .filter(|r| !known.contains(r))
            .take(remaining + 1)
            .collect();
        if matches.len() > remaining {
            return Err(LIMIT);
        }
        let count = self.hits.len();
        for r in matches {
            self.suggest(CUSTOM, r)?
        }
        let added = self.hits.len() - count;
        if added > 0 {
            self.reviewed = false;
        }
        Ok(added)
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
    pub fn after(&self, marker: &str) -> String {
        markdown::replace(
            &self.text,
            self.hits
                .iter()
                .filter(|h| h.selected)
                .map(|h| h.range.clone()),
            marker,
        )
    }
}

pub(crate) fn markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|v| v.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
}

pub(super) struct Entry {
    pub source: Source,
    pub review: Option<Review>,
    pub error: Option<&'static str>,
    pub output: Option<(PathBuf, u64)>,
}

pub(super) struct Batch {
    pub files: Vec<Entry>,
    pub preferences: Preferences,
    pub settings: ocr::Settings,
    pub query: String,
    pub results: PathBuf,
    pub destination: Delivery,
}

impl Review {
    fn memory(&self) -> usize {
        self.text.len()
            + self
                .picture
                .as_ref()
                .map_or(0, |pic| pic.preview_bytes + pic.words.len() * 32)
    }
}

impl Entry {
    pub fn scanned(&mut self, result: Result<Review>) {
        match result {
            Ok(doc) => {
                self.review = Some(doc);
                self.error = None;
            }
            Err(err) => {
                self.error = Some(err);
                self.review = None;
            }
        }
    }
}

// Snapshot only pending inputs. Completed reviews stay with the editor during scanning.
pub(super) struct Scan {
    pending: Vec<(usize, Source)>,
    enabled: Flags,
    settings: ocr::Settings,
    query: String,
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
        let read = self.enabled.contains(&true) || !self.query.trim().is_empty();
        for (n, (i, source)) in self.pending.into_iter().enumerate() {
            if p.check().is_err() {
                break;
            }
            p.file.store(i + 1, Relaxed);
            let result = (|| {
                let md = markdown_file(&source.path);
                let _lock = p.acquire(read && !md)?;
                let mut doc = Review::extract(
                    &source,
                    read.then_some(self.settings),
                    if read && !md { models? } else { None },
                    p,
                    |image, size| {
                        if image.len() > self.budget {
                            return Err(LIMIT);
                        }
                        ready(i, ScanEvent::Preview((image, size)));
                        Ok(())
                    },
                )?;
                let used = doc.memory();
                if used > self.budget {
                    return Err(LIMIT);
                }
                for (id, r) in detect::find(&doc.text, self.enabled, p)? {
                    doc.suggest(id, r)?
                }
                doc.search(&self.query)?;
                doc.hits.sort_by_key(|h| h.category);
                p.check()?;
                self.budget -= used;
                Ok(doc)
            })();
            if p.check().is_err() {
                break;
            }
            p.done.store(self.completed + n + 1, Relaxed);
            ready(i, ScanEvent::Complete(result));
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
                    review: None,
                    error: None,
                    output: None,
                })
                .collect(),
            preferences,
            settings,
            query,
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
                e.output.is_none()
                    && e.review.is_none()
                    && only.map_or(e.error.is_none(), |n| n == *i)
            })
            .map(|(i, e)| (i, e.source.clone()))
            .collect();
        let used = self
            .files
            .iter()
            .filter_map(|e| e.review.as_ref())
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
            && self.files.iter().all(|e| {
                e.output.is_some() || e.review.as_ref().map_or(e.error.is_some(), |d| d.reviewed)
            })
            && self
                .files
                .iter()
                .any(|e| e.output.is_none() && e.review.as_ref().is_some_and(|r| r.selected() > 0))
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
            if let Some(doc) = &e.review
                && e.output.is_none()
                && doc.selected() > 0
            {
                match output::save(
                    &e.source.path,
                    doc,
                    &self.preferences.marker,
                    &self.destination,
                    &self.results,
                    p,
                ) {
                    Ok(file) => {
                        e.output = Some(file);
                        e.error = None
                    }
                    Err(err) => {
                        e.error = Some(err);
                        if err == CHANGED {
                            e.review = None
                        }
                    }
                }
            }
            p.done.store(i + 1, Relaxed);
        }
    }
}
