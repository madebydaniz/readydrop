use super::*;
use std::process::Command;

fn even(v: f64) -> u32 {
    ((v / 2.).round() as u32).max(1).saturating_mul(2)
}
pub(super) fn resize(d: (u32, u32), s: &Step) -> Result<(u32, u32)> {
    let (w, h) = (d.0 as f64, d.1 as f64);
    if s.size == 0 {
        return Err(INVALID.into());
    }
    let mut factor = s.size as f64
        / match s.axis {
            Axis::Long => w.max(h),
            Axis::Width => w,
            Axis::Height => h,
            Axis::Percent => 100.,
        };
    if !s.upscale {
        factor = factor.min(1.)
    }
    let out = (even(w * factor), even(h * factor));
    if out.0 > 8192 || out.1 > 8192 || out.0 * out.1 > 35_000_000 {
        return Err(INVALID.into());
    }
    Ok(out)
}

fn rate(c: &mut Command, encoder: &str, step: &Step, hw: bool, bitrate: Option<u64>) {
    let level = match step.effort {
        Effort::Fast => 0,
        Effort::Balanced => 1,
        Effort::Small => 2,
    };
    let q = u32::from(step.quality.clamp(1, 100));
    c.args(["-c:v:0", encoder, "-threads:v", "4"]);
    if let Some(b) = bitrate {
        c.args(["-b:v", &b.to_string()]);
    } else if hw {
        if encoder.ends_with("videotoolbox") {
            c.args(["-q:v", &q.to_string()]);
        } else {
            c.args(["-b:v", &(250_000 + q * q * 1200).to_string()]);
        }
    } else {
        let crf = match encoder {
            "libx264" | "libx265" => 42 - q * 32 / 100,
            "librav1e" => 210 - q * 180 / 100,
            _ => 58 - q * 46 / 100,
        };
        c.args([
            if encoder == "librav1e" { "-qp" } else { "-crf" },
            &crf.to_string(),
        ]);
        if matches!(encoder, "libvpx-vp9" | "libaom-av1") {
            c.args(["-b:v", "0"]);
        }
    }
    match encoder {
        "libx264" | "libx265" => {
            c.args(["-preset", ["veryfast", "medium", "slow"][level]]);
        }
        "libsvtav1" => {
            c.args(["-preset", ["11", "9", "6"][level], "-svtav1-params", "lp=4"]);
        }
        "libvpx-vp9" | "libaom-av1" => {
            c.args(["-cpu-used", ["6", "4", "2"][level]]);
        }
        "librav1e" => {
            c.args(["-speed", ["10", "8", "6"][level]]);
        }
        _ => (),
    }
    if encoder == "libx265" {
        c.args(["-x265-params", "pools=2:log-level=error"]);
    }
}
pub(super) struct Render<'a> {
    pub rt: &'a Runtime,
    pub source: &'a Path,
    pub info: &'a Info,
    pub steps: &'a [Step],
    pub progress: &'a Progress,
}
pub(super) struct Product {
    pub path: PathBuf,
    pub info: Info,
    pub note: String,
}
impl Render<'_> {
    pub fn make(&self, dir: &Path) -> Result<Product> {
        let mut r = self.render(dir)?;
        for s in self.steps.iter().filter(|s| s.tool == Tool::Strip) {
            let (after, note) = tags::strip(self.rt, &r.path, &r.info, s.metadata, self.progress)?;
            r.info = after;
            r.note.push_str(&format!(" · {note}"));
        }
        Ok(r)
    }
    fn render(&self, dir: &Path) -> Result<Product> {
        let step = self.steps.last().ok_or_else(|| INVALID.to_string())?;
        let i = self.info;
        if self.steps.iter().all(|s| s.tool == Tool::Strip) {
            let path = dir.join(format!("{}.{}", uuid::Uuid::new_v4(), i.container.ext()));
            use std::io::{Read, Write};
            let mut input = fs::File::open(self.source).map_err(io)?;
            let mut out = fs::File::create_new(&path).map_err(io)?;
            let mut buf = vec![0; 256 << 10];
            self.progress.duration.store(i.bytes, Relaxed);
            self.progress.micros.store(0, Relaxed);
            loop {
                self.progress.check()?;
                let n = input.read(&mut buf).map_err(io)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(io)?;
                self.progress.micros.fetch_add(n as u64, Relaxed);
            }
            return Ok(Product {
                path,
                info: i.clone(),
                note: "ISO BMFF".into(),
            });
        }
        if i.hdr() {
            return Err(HDR.into());
        }
        let mut filters = Vec::new();
        let mut dims = i.dims();
        if !matches!(
            i.video().sample_aspect_ratio.as_str(),
            "" | "1:1" | "N/A" | "0:1"
        ) {
            filters.push(format!("scale={}:{},setsar=1", dims.0, dims.1));
        }
        for s in self.steps {
            if s.tool == Tool::Crop {
                let (w, h, x, y) = s.crop.rect(dims)?;
                dims = (w, h);
                filters.push(format!("crop={w}:{h}:{x}:{y}"));
            }
            if s.tool == Tool::Watermark {
                filters.push(s.mark.filter(dir, dims)?);
            }
            if s.tool == Tool::Resize {
                dims = resize(dims, s)?;
                filters.push(format!(
                    "scale={}:{}:flags=lanczos,setsar=1",
                    dims.0, dims.1
                ));
            }
        }
        let output = if step.tool == Tool::Convert {
            step.output
        } else {
            Output {
                container: i.container,
                codec: i.codec().ok_or("video-codec")?,
            }
        };
        if step.tool == Tool::Convert && output.container != output.codec.output() {
            return Err(INVALID.into());
        }
        let enc = self
            .rt
            .encoders
            .iter()
            .find(|e| e.codec == output.codec)
            .ok_or("video-codec")?;
        let hw = enc.hardware.filter(|_| step.hardware);
        let mut last = String::new();
        for encoder in hw.into_iter().chain([enc.software]) {
            self.progress.check()?;
            let path = dir.join(format!(
                "{}.{}",
                uuid::Uuid::new_v4(),
                output.container.ext()
            ));
            let mut c = self.rt.command();
            c.current_dir(dir)
                .args(["-protocol_whitelist", "file,pipe", "-threads", "4", "-i"])
                .arg(self.source);
            c.args([
                "-map",
                "0",
                "-map_metadata",
                "0",
                "-map_chapters",
                "0",
                "-c",
                "copy",
            ]);
            if !filters.is_empty() {
                c.args(["-filter:v:0", &filters.join(",")]);
            }
            rate(&mut c, encoder, step, hw == Some(encoder), None);
            c.args(["-pix_fmt", "yuv420p"]);
            if output.codec == Codec::Hevc
                && matches!(output.container, Container::Mp4 | Container::Mov)
            {
                c.args(["-tag:v", "hvc1"]);
            }
            if step.tool == Tool::Convert && i.count("audio") > 0 {
                let target = if output.container == Container::Webm {
                    "libopus"
                } else {
                    "aac"
                };
                for (n, a) in i
                    .streams
                    .iter()
                    .filter(|s| s.codec_type == "audio")
                    .enumerate()
                {
                    if a.codec_name != target.trim_start_matches("lib") {
                        c.args([&format!("-c:a:{n}"), target]);
                    }
                }
            }
            c.arg(&path);
            self.progress
                .duration
                .store((i.seconds * 1e6) as u64, Relaxed);
            self.progress.micros.store(0, Relaxed);
            if let Err(e) = self.rt.encode(&mut c, self.progress) {
                last = e;
                continue;
            }
            let info = self.rt.probe(&path, self.progress)?;
            if info.tracks() != i.tracks()
                || info.chapters != i.chapters
                || info.codec() != Some(output.codec)
            {
                return Err(TRACKS.into());
            }
            if step.tool == Tool::Compress && info.bytes >= i.bytes {
                return Err("video-no-win".into());
            }
            return Ok(Product {
                path,
                info,
                note: encoder.to_string(),
            });
        }
        Err(last)
    }
}
