use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};
mod adapter;
pub(crate) mod auto;
mod batch;
use super::plan::Input;
use adapter::{Plan, Recipe, Task};
use uuid::Uuid;
mod engine;
pub(crate) mod ui;
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Library {
    #[serde(default)]
    defaults: Defaults,
    presets: BTreeMap<String, Recipe>,
    shelf: Option<String>,
    folder: Option<(String, PathBuf)>,
}
mod defaults;
use defaults::Defaults;
pub(super) use defaults::Encoding;
impl Library {
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.presets.keys().map(String::as_str)
    }
}
mod overlay;
mod runtime;
mod tags;
#[cfg(test)]
mod tests;
mod tone;

use runtime::Info;
pub(super) use runtime::Runtime;
type Result<T> = std::result::Result<T, String>;
const CANCEL: &str = "video-cancelled";
const INVALID: &str = "video-invalid";
const UNAVAILABLE: &str = "video-unavailable";
const TRACKS: &str = "video-tracks";
const HDR: &str = "video-hdr-error";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Tool {
    Convert,
    Compress,
    Resize,
    Crop,
    Strip,
    Watermark,
    Speed,
    Mute,
    Gif,
    Sdr,
    Fit,
}
impl Tool {
    pub(crate) const ALL: [Self; 11] = [
        Self::Convert,
        Self::Compress,
        Self::Resize,
        Self::Crop,
        Self::Strip,
        Self::Watermark,
        Self::Speed,
        Self::Mute,
        Self::Gif,
        Self::Sdr,
        Self::Fit,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Convert => "video-convert",
            Self::Compress => "video-compress",
            Self::Resize => "video-resize",
            Self::Crop => "video-crop",
            Self::Strip => "video-strip",
            Self::Watermark => "video-watermark",
            Self::Speed => "video-speed",
            Self::Mute => "video-mute",
            Self::Gif => "video-gif",
            Self::Sdr => "video-sdr",
            Self::Fit => "video-fit",
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Container {
    Mp4,
    Webm,
    Mov,
    Mkv,
    Gif,
}
impl Container {
    fn for_path(p: &Path) -> Option<Self> {
        match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" => Some(Self::Mp4),
            "mov" => Some(Self::Mov),
            "webm" => Some(Self::Webm),
            "mkv" => Some(Self::Mkv),
            _ => None,
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Webm => "webm",
            Self::Mov => "mov",
            Self::Mkv => "mkv",
            Self::Gif => "gif",
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Codec {
    H264,
    Hevc,
    Vp9,
    Av1,
}
impl Codec {
    fn name(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Vp9 => "vp9",
            Self::Av1 => "av1",
        }
    }
    fn output(self) -> Container {
        match self {
            Self::H264 | Self::Hevc => Container::Mp4,
            Self::Vp9 | Self::Av1 => Container::Webm,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Output {
    container: Container,
    codec: Codec,
}
impl From<Codec> for Output {
    fn from(codec: Codec) -> Self {
        Self {
            container: codec.output(),
            codec,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Axis {
    Long,
    Width,
    Height,
    Percent,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Effort {
    Fast,
    Balanced,
    Small,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Step {
    tool: Tool,
    output: Output,
    quality: u8,
    effort: Effort,
    hardware: bool,
    axis: Axis,
    size: u32,
    upscale: bool,
    #[serde(default = "Uuid::new_v4")]
    id: Uuid,
    #[serde(skip)]
    inputs: Vec<Input>,
    keep: bool,
    speed: u16,
    constant: bool,
    fps: u8,
    repeat: bool,
    target_kb: u64,
    reduce: bool,
    metadata: super::metadata::Selection,
    crop: overlay::Crop,
    mark: overlay::Mark,
}
impl Step {
    fn new(tool: Tool) -> Self {
        let params = Encoding::factory(tool);
        Self {
            tool,
            output: params.output.unwrap_or_else(|| Codec::H264.into()),
            quality: params.quality,
            effort: params.effort,
            hardware: params.hardware,
            axis: Axis::Long,
            size: 1280,
            upscale: false,
            id: Uuid::new_v4(),
            inputs: Vec::new(),
            keep: false,
            speed: 150,
            constant: false,
            fps: 12,
            repeat: true,
            target_kb: 5000,
            reduce: false,
            metadata: Default::default(),
            crop: Default::default(),
            mark: Default::default(),
        }
    }
}
#[derive(Default, Clone)]
struct Progress {
    cancel: Arc<AtomicBool>,
    micros: Arc<AtomicU64>,
    duration: Arc<AtomicU64>,
    item: Arc<AtomicU64>,
    attempt: Arc<AtomicU64>,
    sample: bool,
    stage: Arc<AtomicU64>,
}
impl Progress {
    fn spawn<T, F>(&self, cx: &gpui::App, run: F) -> impl Future<Output = T> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(Self) -> T + Send + 'static,
    {
        let cancel = self.clone();
        let progress = self.clone();
        super::spawn_job(cx, move || cancel.stop(), move || run(progress))
    }

    fn check(&self) -> Result<()> {
        if self.cancel.load(Relaxed) {
            Err(CANCEL.into())
        } else {
            Ok(())
        }
    }
    fn stop(&self) {
        self.cancel.store(true, Relaxed)
    }
}
pub(crate) fn is_video(p: &Path) -> bool {
    Container::for_path(p).is_some()
}
fn io(e: std::io::Error) -> String {
    e.to_string()
}
impl Library {
    pub(super) fn valid(&self) -> bool {
        self.defaults.valid()
            && self.presets.values().all(Recipe::valid)
            && self
                .shelf
                .as_ref()
                .is_none_or(|k| self.presets.contains_key(k))
            && self
                .folder
                .as_ref()
                .is_none_or(|(k, p)| p.is_absolute() && self.presets.contains_key(k))
    }
}
