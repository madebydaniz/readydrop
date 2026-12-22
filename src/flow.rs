mod job;
mod metadata;
mod ocr;
mod plan;
mod recipes;
pub(crate) mod ui;
pub(crate) mod video;
pub(crate) use recipes::Defaults;
mod pdf;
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
}
use Tool::*;

impl Tool {
    pub(crate) const GROUPS: [&'static [Self]; 2] = [
        &[Resize, Convert, Compress, Strip],
        &[Images, Merge, Combine, Optimize, Searchable],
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
        }
    }
    fn document(self) -> bool {
        matches!(self, Images | Merge | Combine)
    }
    fn combined(self) -> bool {
        self.document() || self == Extract
    }
    fn uses_ocr(self) -> bool {
        matches!(self, Extract | Searchable)
    }
    fn uses_results(self) -> bool {
        self.combined() || self == Searchable
    }
    fn can_update(self) -> bool {
        matches!(self, Resize | Compress | Strip | Optimize)
    }
    fn accepts(self, kind: Kind) -> bool {
        match self {
            Merge | Optimize | Searchable => matches!(kind, Kind::Pdf(_)),
            Combine => matches!(kind, Kind::Image(..) | Kind::Pdf(_)),
            Extract => matches!(kind, Kind::Image(..) | Kind::Pdf(_) | Kind::ReadPdf(_)),
            _ => matches!(kind, Kind::Image(..)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Format {
    Jpeg,
    Png,
    Webp,
}
impl Format {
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
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Image(Format, u32, u32),
    Pdf(usize),
    ReadPdf(usize),
    Text,
}
impl Kind {
    fn pages(self) -> usize {
        match self {
            Self::Image(..) => 1,
            Self::Pdf(n) | Self::ReadPdf(n) => n,
            Self::Text => 0,
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Self::Image(fmt, ..) => fmt.ext(),
            Self::Pdf(_) | Self::ReadPdf(_) => "pdf",
            Self::Text => "txt",
        }
    }
}
fn inspect(data: &[u8]) -> Result<Kind> {
    if data.starts_with(b"%PDF-") {
        return pdf::read(data).map(|(_, n)| Kind::Pdf(n));
    }
    pixels::decode(data).map(|p| p.kind())
}
