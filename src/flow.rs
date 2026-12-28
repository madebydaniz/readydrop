mod job;
pub(crate) mod markdown;
mod metadata;
pub(crate) mod ocr;
mod plan;
mod recipes;
pub(crate) mod redact;
pub(crate) mod ui;
pub(crate) mod video;
pub(crate) use recipes::{Defaults, valid_store};
mod pdf;
mod word;
use plan::*;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use uuid::Uuid;
mod pixels;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "flow-damaged";
const LIMIT: &str = "flow-limit";
const UNSUPPORTED: &str = "flow-unsupported";

// Window teardown requests cancellation but can leave a helper alive on quit.
// Keep GPUI's bounded shutdown open until the worker drops its staging files.
pub(crate) fn spawn_job<T, C, F>(
    cx: &gpui::App,
    cancel: C,
    run: F,
) -> impl Future<Output = T> + use<T, C, F>
where
    T: Send + 'static,
    C: Fn() + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (worker, finished) = async_channel::bounded::<()>(1);
    let quit = cx.on_app_quit(move |_| {
        cancel();
        let finished = finished.clone();
        async move {
            let _ = finished.recv().await;
        }
    });
    let task = cx.background_executor().spawn(async move {
        let _worker = worker;
        run()
    });
    async move {
        let _quit = quit;
        task.await
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Tool {
    Resize,
    Convert,
    Compress,
    Strip,
    Images,
    Merge,
    Combine,
    Optimize,
    Extract,
    Searchable,
    Markdown,
    Word,
}
use Tool::*;

impl Tool {
    pub(crate) const GROUPS: [&'static [Self]; 2] = [
        &[Resize, Convert, Compress, Strip],
        &[Images, Merge, Combine, Optimize, Searchable, Word],
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Resize => "flow-resize",
            Convert => "flow-convert",
            Compress => "flow-compress",
            Strip => "flow-strip",
            Images => "flow-images",
            Merge => "flow-merge",
            Combine => "flow-combine",
            Optimize => "flow-optimize",
            Extract => "flow-extract",
            Searchable => "flow-searchable",
            Word => "flow-word",
            Markdown => "flow-markdown",
        }
    }
    fn document(self) -> bool {
        matches!(self, Images | Merge | Combine)
    }
    fn combined(self) -> bool {
        self.document() || self == Extract
    }
    fn uses_ocr(self) -> bool {
        matches!(self, Extract | Searchable | Word)
    }
    fn uses_results(self) -> bool {
        self.combined() || matches!(self, Searchable | Word | Markdown)
    }
    fn can_update(self) -> bool {
        matches!(self, Resize | Compress | Strip | Optimize)
    }
    fn quick_output(self, managed: bool) -> QuickOutput {
        if managed || self.uses_results() {
            QuickOutput::Results
        } else if self.can_update() {
            QuickOutput::CopyOrUpdate
        } else {
            QuickOutput::Copy
        }
    }

    pub(crate) fn accepts_media(self, media: MediaKind) -> bool {
        match self {
            Merge | Optimize | Searchable | Word | Markdown => media == MediaKind::Pdf,
            Combine | Extract => true,
            _ => media == MediaKind::Image,
        }
    }

    fn accepts(self, kind: Kind) -> bool {
        match kind {
            Kind::Image(..) => self.accepts_media(MediaKind::Image),
            Kind::Pdf(_) => self.accepts_media(MediaKind::Pdf),
            Kind::ReadPdf(_) => matches!(self, Extract | Word | Markdown),
            Kind::Docx | Kind::Xlsx => self == Markdown,
            Kind::Markdown => false,
            Kind::Text => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum QuickOutput {
    Results,
    CopyOrUpdate,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MediaKind {
    Image,
    Pdf,
}

impl MediaKind {
    pub(crate) fn sniff(data: &[u8]) -> Option<Self> {
        if is_pdf(data) {
            Some(Self::Pdf)
        } else {
            Format::sniff(data).map(|_| Self::Image)
        }
    }
}

fn is_pdf(data: &[u8]) -> bool {
    data.starts_with(b"%PDF-")
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Format {
    Jpeg,
    Png,
    Webp,
}
impl Format {
    fn sniff(data: &[u8]) -> Option<Self> {
        match image::guess_format(data).ok()? {
            image::ImageFormat::Jpeg => Some(Self::Jpeg),
            image::ImageFormat::Png => Some(Self::Png),
            image::ImageFormat::WebP => Some(Self::Webp),
            _ => None,
        }
    }

    fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Axis {
    Long,
    Width,
    Height,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Page {
    Auto,
    A4,
    Letter,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Fit {
    Contain,
    Cover,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Options {
    axis: Axis,
    limit: u32,
    upscale: bool,
    format: Format,
    quality: u8,
    best: bool,
    black: bool,
    page: Page,
    fit: Fit,
    margin: u32,
    #[serde(default = "metadata::Selection::legacy_strip")]
    metadata: metadata::Selection,
    #[serde(default)]
    ocr: ocr::Settings,
    #[serde(default)]
    markdown: markdown::Settings,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            axis: Axis::Long,
            limit: 1280,
            upscale: false,
            format: Format::Webp,
            quality: 85,
            best: true,
            black: false,
            page: Page::Auto,
            fit: Fit::Contain,
            margin: 0,
            metadata: Default::default(),
            ocr: Default::default(),
            markdown: Default::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Image(Format, u32, u32),
    Pdf(usize),
    ReadPdf(usize),
    Text,
    Markdown,
    Docx,
    Xlsx,
}
impl Kind {
    fn pages(self) -> usize {
        match self {
            Self::Image(..) => 1,
            Self::Pdf(n) | Self::ReadPdf(n) => n,
            Self::Text | Self::Markdown | Self::Docx | Self::Xlsx => 0,
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Self::Image(fmt, ..) => fmt.ext(),
            Self::Pdf(_) | Self::ReadPdf(_) => "pdf",
            Self::Text => "txt",
            Self::Markdown => "md",
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
        }
    }
}
fn inspect(data: &[u8]) -> Result<Kind> {
    if is_pdf(data) {
        return pdf::read(data).map(|(_, n)| Kind::Pdf(n));
    }
    pixels::decode(data).map(|p| p.kind())
}

#[cfg(test)]
pub(crate) fn save_test_recipe(cx: &mut gpui::App) -> std::io::Result<()> {
    let mut plan = Plan {
        files: vec![],
        steps: vec![],
    };
    plan.add(Tool::Resize, Options::default());
    cx.global_mut::<recipes::Store>().update(|lib| {
        lib.recipes.insert("Test".into(), plan.recipe());
    })
}
