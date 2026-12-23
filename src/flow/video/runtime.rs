use super::*;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub(super) struct Encoder {
    pub codec: Codec,
    pub software: &'static str,
    pub hardware: Option<&'static str>,
}
pub(in crate::flow) struct Runtime {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    pub(super) encoders: Vec<Encoder>,
    pub filters: String,
}
type Tags = BTreeMap<String, String>;
#[derive(Clone, Debug, Deserialize, Default)]
#[serde(default)]
pub(super) struct Stream {
    pub codec_type: String,
    pub codec_name: String,
    pub width: u32,
    pub height: u32,
    pub sample_aspect_ratio: String,
    pub avg_frame_rate: String,
    pub pix_fmt: String,
    pub color_transfer: String,
    pub color_space: String,
    pub color_primaries: String,
    pub color_range: String,
    pub side_data_list: Vec<Value>,
    pub tags: Tags,
    pub disposition: BTreeMap<String, i32>,
}
#[derive(Clone, Debug)]
pub(super) struct Info {
    pub bytes: u64,
    pub seconds: f64,
    pub container: Container,
    pub streams: Vec<Stream>,
    pub tags: Tags,
    pub chapters: usize,
}
impl Info {
    pub fn video(&self) -> &Stream {
        self.streams
            .iter()
            .find(|s| s.codec_type == "video")
            .unwrap()
    }
    pub fn codec(&self) -> Option<Codec> {
        [Codec::H264, Codec::Hevc, Codec::Vp9, Codec::Av1]
            .into_iter()
            .find(|c| c.name() == self.video().codec_name)
    }
    pub fn rotation(&self) -> i64 {
        let v = self.video();
        v.side_data_list
            .iter()
            .find_map(|s| s["rotation"].as_i64())
            .or_else(|| v.tags.get("rotate")?.parse().ok())
            .unwrap_or_default()
            .rem_euclid(360)
    }
    pub fn dims(&self) -> (u32, u32) {
        let v = self.video();
        let ratio = v
            .sample_aspect_ratio
            .split_once(':')
            .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?))
            .filter(|n| n.is_finite() && *n > 0.)
            .unwrap_or(1.);
        let w = (v.width as f64 * ratio).round() as u32;
        if self.rotation() % 180 == 0 {
            (w, v.height)
        } else {
            (v.height, w)
        }
    }
    pub fn hdr(&self) -> bool {
        matches!(
            self.video().color_transfer.as_str(),
            "smpte2084" | "arib-std-b67"
        )
    }
    pub fn count(&self, kind: &str) -> usize {
        self.streams.iter().filter(|s| s.codec_type == kind).count()
    }
    pub fn tracks(&self) -> Vec<&str> {
        self.streams.iter().map(|s| s.codec_type.as_str()).collect()
    }
}
fn executable(path: &Path) -> Command {
    let mut c = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.stdin(Stdio::null()).args(["-hide_banner", "-v", "error"]);
    c
}

// Drain both pipes while polling the child so cancellation works even during a stalled read.
fn run(c: &mut Command, progress: &Progress, encode: bool, timeout: u64) -> Result<Vec<u8>> {
    progress.check()?;
    let mut child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| UNAVAILABLE.to_string())?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let pos = progress.micros.clone();
    let stdout = thread::spawn(move || {
        let mut b = Vec::new();
        if encode {
            for line in BufReader::new(out).lines().map_while(|l| l.ok()) {
                if let Some(t) = line
                    .strip_prefix("out_time_us=")
                    .and_then(|n| n.parse().ok())
                {
                    pos.store(t, Relaxed)
                }
            }
        } else {
            out.take(2_097_153).read_to_end(&mut b).map_err(io)?;
            if b.len() > 2_097_152 {
                return Err(INVALID.to_string());
            }
        }
        Ok(b)
    });
    let stderr = thread::spawn(move || {
        let mut msg = vec![];
        let mut r = BufReader::new(err);
        let _ = r.by_ref().take(2048).read_to_end(&mut msg);
        let _ = std::io::copy(&mut r, &mut std::io::sink());
        String::from_utf8_lossy(&msg).trim().to_owned()
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) if progress.check().is_ok() && start.elapsed().as_secs() < timeout => {
                thread::sleep(Duration::from_millis(32))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("video-timeout".to_string());
            }
        }
    };
    let msg = stderr.join().unwrap_or_default();
    let output = stdout.join().map_err(|_| INVALID.to_string())?;
    progress.check()?;
    if !status?.success() {
        return Err(if msg.is_empty() {
            INVALID.into()
        } else {
            msg.chars().take(320).collect()
        });
    }
    output
}
impl Runtime {
    pub fn get() -> Result<&'static Self> {
        static R: OnceLock<Result<Runtime>> = OnceLock::new();
        R.get_or_init(Self::discover).as_ref().map_err(Clone::clone)
    }
    fn discover() -> Result<Self> {
        let mut dirs = vec![];
        if let Some(d) = std::env::var_os("READYDROP_FFMPEG_DIR") {
            dirs.push(PathBuf::from(d))
        }
        if let Some(paths) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&paths))
        }
        #[cfg(target_os = "macos")]
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        let (ffmpeg, ffprobe) = dirs
            .into_iter()
            .filter(|p| p.is_absolute())
            .find_map(|dir| {
                let bin = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
                let (f, p) = (bin("ffmpeg"), bin("ffprobe"));
                (f.is_file() && p.is_file()).then_some((f, p))
            })
            .ok_or_else(|| UNAVAILABLE.to_string())?;
        let p = Progress::default();
        run(executable(&ffprobe).arg("-version"), &p, false, 6)?;
        let list =
            String::from_utf8_lossy(&run(executable(&ffmpeg).arg("-encoders"), &p, false, 6)?)
                .into_owned();
        let filters =
            String::from_utf8_lossy(&run(executable(&ffmpeg).arg("-filters"), &p, false, 6)?)
                .into_owned();
        let mut rt = Self {
            ffmpeg,
            ffprobe,
            encoders: vec![],
            filters,
        };
        for (codec, software, hw) in [
            (
                Codec::H264,
                &["libx264"][..],
                &["h264_videotoolbox", "h264_nvenc", "h264_qsv", "h264_amf"][..],
            ),
            (
                Codec::Hevc,
                &["libx265"],
                &["hevc_videotoolbox", "hevc_nvenc", "hevc_qsv", "hevc_amf"],
            ),
            (Codec::Vp9, &["libvpx-vp9"], &["vp9_qsv"]),
            (
                Codec::Av1,
                &["libsvtav1", "libaom-av1", "librav1e"],
                &["av1_nvenc", "av1_qsv", "av1_amf"],
            ),
        ] {
            let works = |name: &&&str| {
                list.split_whitespace().any(|e| e == **name)
                    && rt.try_encoder(codec, name, hw.contains(name))
            };
            if let Some(&software) = software.iter().find(works) {
                let hardware = hw.iter().find(works).copied();
                rt.encoders.push(Encoder {
                    codec,
                    software,
                    hardware,
                });
            }
        }
        Ok(rt)
    }
    fn try_encoder(&self, codec: Codec, name: &str, hardware: bool) -> bool {
        let Ok(d) = tempfile::tempdir() else {
            return false;
        };
        let file = d.path().join(format!("try.{}", codec.output().ext()));
        let mut cmd = self.command();
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "color=size=320x240:rate=25:d=0.16",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo:d=0.16",
            "-c:a",
            if codec.output() == Container::Mp4 {
                "aac"
            } else {
                "libopus"
            },
        ]);
        engine::rate(&mut cmd, name, &Step::new(Tool::Convert), hardware, None);
        cmd.args(["-pix_fmt", "yuv420p"]).arg(&file);
        let p = Progress::default();
        run(&mut cmd, &p, true, 12).is_ok()
            && self
                .probe(&file, &p)
                .is_ok_and(|i| i.codec() == Some(codec) && i.count("audio") == 1)
    }
    pub fn has(&self, filter: &str) -> bool {
        self.filters
            .lines()
            .any(|s| s.split_whitespace().nth(1) == Some(filter))
    }
    pub fn command(&self) -> Command {
        let mut c = executable(&self.ffmpeg);
        c.args([
            "-nostdin",
            "-nostats",
            "-progress",
            "pipe:1",
            "-filter_threads",
            "2",
            "-filter_complex_threads",
            "2",
        ]);
        c
    }
    pub(super) fn encode(&self, c: &mut Command, p: &Progress) -> Result<()> {
        run(c, p, true, 86400).map(drop)
    }
    pub(super) fn probe(&self, path: &Path, p: &Progress) -> Result<Info> {
        let mut cmd = executable(&self.ffprobe);
        cmd.args([
            "-protocol_whitelist",
            "file,pipe",
            "-format_whitelist",
            "mov,matroska,webm,gif",
            "-show_format",
            "-show_streams",
            "-show_chapters",
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
        let mut json: Value = serde_json::from_slice(&run(&mut cmd, p, false, 25)?)
            .map_err(|_| INVALID.to_string())?;
        let streams: Vec<Stream> =
            serde_json::from_value(json["streams"].take()).map_err(|_| INVALID.to_string())?;
        let fmt = &json["format"];
        let seconds = fmt["duration"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or_default();
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let container = match fmt["format_name"].as_str().unwrap_or("").split(',').next() {
            Some("mov") => {
                if ext == "mov" {
                    Container::Mov
                } else {
                    Container::Mp4
                }
            }
            Some("matroska") => {
                if ext == "webm" {
                    Container::Webm
                } else {
                    Container::Mkv
                }
            }
            Some("gif") => Container::Gif,
            _ => return Err(INVALID.into()),
        };
        let info = Info {
            seconds,
            container,
            bytes: fs::metadata(path).map_err(io)?.len(),
            streams,
            tags: serde_json::from_value(fmt["tags"].clone()).unwrap_or_default(),
            chapters: json["chapters"].as_array().map_or(0, Vec::len),
        };
        if info.count("video") != 1
            || info.streams.len() > 32
            || info.video().disposition.get("attached_pic") == Some(&1)
        {
            return Err(TRACKS.into());
        }
        let (w, h) = info.dims();
        if !seconds.is_finite()
            || seconds <= 0.
            || w == 0
            || h == 0
            || w > 16384
            || h > 16384
            || u64::from(w) * u64::from(h) > 67_108_864
        {
            return Err(INVALID.into());
        }
        Ok(info)
    }
}
