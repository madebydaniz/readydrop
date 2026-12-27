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
    if !s.upscale && (d.0 < 2 || d.1 < 2) {
        return Err(INVALID.into());
    }
    let mut out = (even(w * factor), even(h * factor));
    if !s.upscale {
        out = (out.0.min(d.0 & !1), out.1.min(d.1 & !1));
    }
    if out.0 > 8192 || out.1 > 8192 || out.0 * out.1 > 35_000_000 {
        return Err(INVALID.into());
    }
    Ok(out)
}

pub(super) fn rate(c: &mut Command, encoder: &str, step: &Step, hw: bool, bitrate: Option<u64>) {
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
            copy(
                self.source,
                fs::File::create_new(&path).map_err(io)?,
                i.bytes,
                self.progress,
            )?;
            return Ok(Product {
                path,
                info: i.clone(),
                note: "ISO BMFF".into(),
            });
        }
        let mute = self.steps.iter().any(|s| s.tool == Tool::Mute);
        if mute && i.count("audio") == 0 {
            return Err("video-no-audio".into());
        }
        if mute
            && self
                .steps
                .iter()
                .all(|s| matches!(s.tool, Tool::Mute | Tool::Strip))
        {
            return self.remux(dir);
        }
        let sdr = step.tool == Tool::Sdr;
        if i.hdr() != sdr
            || (!sdr
                && (i.video().color_space.starts_with("bt2020")
                    || i.video().color_primaries == "bt2020"))
        {
            return Err(HDR.into());
        }
        if step.tool == Tool::Gif {
            return self.gif(dir, step);
        }
        let speed = step.tool == Tool::Speed;
        let factor = step.speed as f64 / 100.;
        if speed
            && (!(0.25..=4.).contains(&factor)
                || i.chapters > 0
                || i.streams.len() != 1 + i.count("audio"))
        {
            return Err(TRACKS.into());
        }
        let mut filters = Vec::new();
        let mut dims = i.dims();
        if sdr {
            filters.push(tone::filter(dir, i, self.progress)?)
        }
        if speed {
            filters.push(format!("setpts=PTS/{factor}"))
        }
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
        let fit = step.tool == Tool::Fit;
        let cap = step.target_kb.checked_mul(1000).ok_or(INVALID)?;
        let mut bps = (cap as f64 * 7.2 / i.seconds) as u64;
        bps = bps.saturating_sub(i.count("audio") as u64 * 96_000);
        if fit && !(8000..=2_000_000_000).contains(&bps) {
            return Err("video-cap".into());
        }
        let mut last = String::new();
        for n in 0..if fit { 5 } else { 1 } {
            self.progress.attempt.store(n + 1, Relaxed);
            let mut filters = filters.clone();
            if fit && step.reduce && (n >= 2 || bps as f64 / ((dims.0 * dims.1) as f64) < 1.) {
                let ratio = 0.8_f64.powi((n as i32).max(1));
                let (w, h) = (even(dims.0 as f64 * ratio), even(dims.1 as f64 * ratio));
                if w >= 64 && h >= 64 {
                    filters.push(format!("scale={w}:{h},setsar=1"))
                }
            }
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
                rate(
                    &mut c,
                    encoder,
                    step,
                    hw == Some(encoder),
                    fit.then_some(bps),
                );
                c.args(["-pix_fmt", "yuv420p"]);
                if output.codec == Codec::Hevc
                    && matches!(output.container, Container::Mp4 | Container::Mov)
                {
                    c.args(["-tag:v", "hvc1"]);
                }
                if mute {
                    c.arg("-an");
                }
                if sdr {
                    if encoder == "libx265" {
                        c.args(["-x265-params","pools=2:log-level=error:colorprim=bt709:transfer=bt709:colormatrix=bt709"]);
                    }
                    c.args([
                        "-color_trc",
                        "bt709",
                        "-colorspace",
                        "bt709",
                        "-color_primaries",
                        "bt709",
                        "-color_range",
                        "tv",
                    ]);
                }
                if speed {
                    if step.constant {
                        c.args(["-fps_mode", "cfr"]);
                    } else {
                        c.args(["-fps_mode", "passthrough", "-enc_time_base:v", "1:60000"]);
                    }
                    if i.count("audio") > 0 {
                        let tempo = factor.sqrt();
                        c.args([
                            "-af",
                            &format!("asetpts=PTS-STARTPTS+STARTPTS/{factor},atempo={tempo},atempo={tempo}"),
                        ]);
                    }
                }
                if (step.tool == Tool::Convert || speed || fit) && !mute && i.count("audio") > 0 {
                    let target = if output.container == Container::Webm {
                        "libopus"
                    } else {
                        "aac"
                    };
                    if fit {
                        c.args(["-b:a", "96k"]);
                    }
                    for (n, a) in i
                        .streams
                        .iter()
                        .filter(|s| s.codec_type == "audio")
                        .enumerate()
                    {
                        if fit || speed || a.codec_name != target.trim_start_matches("lib") {
                            c.args([&format!("-c:a:{n}"), target]);
                        }
                    }
                }
                if self.progress.sample {
                    c.args(["-t", "1.2"]);
                }
                c.arg(&path);
                self.progress.duration.store(
                    (i.seconds * 1e6 / if speed { factor } else { 1. }) as u64,
                    Relaxed,
                );
                self.progress.micros.store(0, Relaxed);
                if let Err(e) = self.rt.encode(&mut c, self.progress) {
                    if e == CANCEL {
                        return Err(e);
                    }
                    last = e;
                    continue;
                }
                let info = self.rt.probe(&path, self.progress)?;
                if sdr
                    && (info.hdr()
                        || info.video().color_transfer != "bt709"
                        || info.video().color_primaries != "bt709")
                {
                    return Err(HDR.into());
                }
                if info.tracks()
                    != i.tracks()
                        .into_iter()
                        .filter(|t| !mute || *t != "audio")
                        .collect::<Vec<_>>()
                    || info.chapters != i.chapters
                    || info.codec() != Some(output.codec)
                {
                    return Err(TRACKS.into());
                }
                if fit && info.bytes > cap {
                    bps = ((bps as f64 * cap as f64 / info.bytes as f64 * 0.88) as u64).max(8000);
                    fs::remove_file(path).map_err(io)?;
                    last = "video-cap".into();
                    break;
                }
                return Ok(Product {
                    path,
                    info,
                    note: encoder.to_string(),
                });
            }
            if last != "video-cap" {
                break;
            }
        }
        Err(last)
    }
}
impl Render<'_> {
    fn simple(&self, dir: &Path, ext: &str, args: &[&str]) -> Result<Product> {
        let path = dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
        let mut cmd = self.rt.command();
        cmd.args(["-threads", "4", "-protocol_whitelist", "file,pipe", "-i"])
            .arg(self.source)
            .args(args);
        if self.progress.sample {
            cmd.args(["-t", "1.2"]);
        }
        cmd.arg(&path);
        self.progress
            .duration
            .store((self.info.seconds * 1e6) as u64, Relaxed);
        self.progress.micros.store(0, Relaxed);
        self.rt.encode(&mut cmd, self.progress)?;
        let info = self.rt.probe(&path, self.progress)?;
        Ok(Product {
            path,
            info,
            note: ext.into(),
        })
    }
    fn remux(&self, dir: &Path) -> Result<Product> {
        let i = self.info;
        let r = self.simple(
            dir,
            i.container.ext(),
            &[
                "-map",
                "0",
                "-map_metadata",
                "0",
                "-map_chapters",
                "0",
                "-an",
                "-c",
                "copy",
            ],
        )?;
        if !tags::same_display(i, &r.info)
            || r.info.chapters != i.chapters
            || r.info
                .streams
                .iter()
                .map(|s| (&s.codec_type, &s.codec_name))
                .ne(i
                    .streams
                    .iter()
                    .filter(|s| s.codec_type != "audio")
                    .map(|s| (&s.codec_type, &s.codec_name)))
        {
            return Err(TRACKS.into());
        }
        Ok(r)
    }
    fn gif(&self, dir: &Path, s: &Step) -> Result<Product> {
        if !(1..=50).contains(&s.fps) || s.size > 1920 {
            return Err(INVALID.into());
        }
        let (w, h) = resize(self.info.dims(), s)?;
        let filters = format!(
            "fps={},scale={w}:{h}:flags=lanczos,setsar=1,split[a][b];[a]palettegen=stats_mode=single[pal];[b][pal]paletteuse=new=1",
            s.fps
        );
        self.simple(
            dir,
            "gif",
            &[
                "-map",
                "0:v:0",
                "-vf",
                &filters,
                "-loop",
                if s.repeat { "0" } else { "-1" },
            ],
        )
    }
}

fn copy(from: &Path, mut out: fs::File, bytes: u64, p: &Progress) -> Result<()> {
    use std::io::Write;
    stream(fs::File::open(from).map_err(io)?, bytes, p, |chunk| {
        out.write_all(chunk)
    })?;
    out.sync_all().map_err(io)
}

pub(super) fn stream(
    mut input: fs::File,
    bytes: u64,
    p: &Progress,
    mut consume: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<()> {
    use std::io::Read;
    let mut buf = vec![0; 256 << 10];
    let mut total = 0;
    p.duration.store(bytes, Relaxed);
    p.micros.store(0, Relaxed);
    loop {
        p.check()?;
        let n = input.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > bytes {
            return Err("transfer-changed".into());
        }
        consume(&buf[..n]).map_err(io)?;
        p.micros.fetch_add(n as u64, Relaxed);
    }
    if total != bytes {
        return Err("transfer-changed".into());
    }
    p.check()
}
