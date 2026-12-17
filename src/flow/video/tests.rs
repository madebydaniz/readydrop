use super::*;
pub(super) fn rt() -> Option<&'static Runtime> {
    match Runtime::get() {
        Ok(r) => Some(r),
        Err(e) if std::env::var_os("RD_VIDEO_TEST").is_none() => {
            eprintln!("FFmpeg runtime unavailable: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}
pub(super) fn fixture(rt: &Runtime, dir: &Path) -> PathBuf {
    let path = dir.join("sample.mp4");
    let mut c = rt.command();
    c.args([
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=320x180:r=24:d=2",
        "-f",
        "lavfi",
        "-i",
        "sine=duration=2",
        "-c:v",
        "libx264",
        "-crf",
        "10",
        "-c:a",
        "aac",
        "-metadata",
        "title=Demo",
        "-metadata",
        "artist=Someone",
        "-metadata",
        "creation_time=2026-02-01T10:00:00Z",
        "-metadata",
        "location=+12.5000+010.0000/",
    ])
    .arg(&path);
    rt.encode(&mut c, &Progress::default()).unwrap();
    path
}
fn process(rt: &Runtime, path: &Path, steps: &[Step]) -> Result<engine::Product> {
    let p = Progress::default();
    let info = rt.probe(path, &p)?;
    engine::Render {
        rt,
        source: path,
        info: &info,
        steps,
        progress: &p,
    }
    .make(path.parent().unwrap())
}
#[test]
fn dimensions() {
    let mut s = Step::new(Tool::Resize);
    for (axis, size, expected) in [
        (Axis::Width, 640, (640, 360)),
        (Axis::Height, 270, (480, 270)),
        (Axis::Long, 3840, (1920, 1080)),
        (Axis::Percent, 50, (960, 540)),
    ] {
        s.axis = axis;
        s.size = size;
        assert_eq!(engine::resize((1920, 1080), &s), Ok(expected));
    }
}
#[test]
fn codecs_and_size() {
    let Some(rt) = rt() else { return };
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(rt, dir.path());
    let original = fs::read(&path).unwrap();
    assert!(rt.encoders.iter().any(|e| e.codec == Codec::H264));
    for enc in &rt.encoders {
        let mut s = Step::new(Tool::Convert);
        s.output = enc.codec.into();
        let r = process(rt, &path, std::slice::from_ref(&s)).unwrap();
        assert_eq!(r.info.codec(), Some(enc.codec));
        assert_eq!(r.info.count("audio"), 1);
        eprintln!("{:?} via {} -> {} bytes", s.output, r.note, r.info.bytes);
        if enc.hardware.is_some() {
            s.hardware = true;
            let h = process(rt, &path, &[s]).unwrap();
            eprintln!("hardware path {}", h.note);
        }
    }
    let mut s = Step::new(Tool::Resize);
    s.size = 160;
    assert_eq!(process(rt, &path, &[s]).unwrap().info.dims(), (160, 90));
    let out = process(rt, &path, &[Step::new(Tool::Compress)]).unwrap();
    assert!(out.info.bytes < original.len() as u64);
    assert_eq!(original, fs::read(&path).unwrap());
    let p = Progress::default();
    p.stop();
    assert_eq!(rt.probe(&path, &p).unwrap_err(), CANCEL);
}
#[test]
fn private_tags_and_artwork() {
    let Some(rt) = rt() else { return };
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(rt, dir.path());
    let original = fs::read(&path).unwrap();
    let s = Step::new(Tool::Strip);
    let r = process(rt, &path, std::slice::from_ref(&s)).unwrap();
    eprintln!("removed {}", r.note);
    assert_eq!(r.info.tags["title"], "Demo");
    assert!(!r.info.tags.contains_key("artist") && !r.info.tags.contains_key("location"));
    assert!(
        r.info
            .streams
            .iter()
            .all(|s| !s.tags.contains_key("creation_time"))
    );
    let payload = |b: &[u8]| {
        let start = b.windows(4).position(|w| w == b"mdat").unwrap();
        b[start..b.windows(4).position(|w| w == b"moov").unwrap()].to_vec()
    };
    assert_eq!(payload(&original), payload(&fs::read(r.path).unwrap()));
    let mut mark = Step::new(Tool::Watermark);
    mark.mark.text = "سلام دنیا".into();
    mark.mark.angle = 20;
    let (img, rtl) = mark.mark.raster().unwrap();
    assert!(rtl && img.width() > img.height());
    let logo = dir.path().join("mark.png");
    img.save(&logo).unwrap();
    let mut crop = Step::new(Tool::Crop);
    crop.crop.shape = overlay::Shape::Square;
    let r = process(
        rt,
        &path,
        &[crop, mark.clone(), s, Step::new(Tool::Compress)],
    )
    .unwrap();
    assert_eq!(r.info.dims(), (180, 180));
    assert!(!r.info.tags.contains_key("artist"));
    mark.mark.logo = Some(logo.clone());
    let marked = process(rt, &path, &[mark]).unwrap();
    if let Some(e) = std::env::var_os("RD_VIDEO_EVIDENCE") {
        let d = PathBuf::from(e);
        fs::copy(logo, d.join("rtl.png")).unwrap();
        fs::copy(marked.path, d.join("logo.mp4")).unwrap();
        fs::copy(r.path, d.join("cropped-rtl.mp4")).unwrap();
    }
    assert_eq!(original, fs::read(path).unwrap());
}
#[test]
fn timing_mute_gif_and_cap() {
    let Some(rt) = rt() else { return };
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(rt, dir.path());
    let mute = process(rt, &path, &[Step::new(Tool::Mute)]).unwrap();
    assert_eq!(mute.info.count("audio"), 0);
    let mut s = Step::new(Tool::Speed);
    for n in [200, 50] {
        s.speed = n;
        s.constant = n == 200;
        let out = process(rt, &path, std::slice::from_ref(&s)).unwrap();
        assert_eq!(out.info.count("audio"), 1);
        assert!((out.info.seconds - 200. / n as f64).abs() < 0.18);
        eprintln!("{n}% {:.3}s", out.info.seconds)
    }
    let mut g = Step::new(Tool::Gif);
    g.size = 160;
    let r = process(rt, &path, &[g]).unwrap();
    assert_eq!(r.info.dims(), (160, 90));
    assert_eq!(r.info.container, Container::Gif);
    let mut fit = Step::new(Tool::Fit);
    fit.target_kb = 75;
    fit.reduce = true;
    let r = process(rt, &path, &[fit.clone()]).unwrap();
    assert!(r.info.bytes <= 75000);
    eprintln!("cap 75000 -> {}", r.info.bytes);
    fit.target_kb = 1;
    assert!(matches!(process(rt,&path,&[fit]),Err(e) if e=="video-cap"));
}
#[test]
fn hdr_remux_and_explicit_sdr() {
    let Some(rt) = rt() else { return };
    if !rt.encoders.iter().any(|e| e.codec == Codec::Hevc) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(rt, dir.path());
    let dest = dir.path().join("hdr.mp4");
    let mut c = rt.command();
    c.arg("-i")
        .arg(path)
        .args([
            "-pix_fmt",
            "yuv420p10le",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-x265-params",
            "pools=2:log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc",
            "-color_trc",
            "smpte2084",
            "-colorspace",
            "bt2020nc",
            "-color_primaries",
            "bt2020",
            "-color_range",
            "tv",
            "-c:a",
            "copy",
        ])
        .arg(&dest);
    rt.encode(&mut c, &Progress::default()).unwrap();
    assert!(
        process(rt, &dest, &[Step::new(Tool::Mute)])
            .unwrap()
            .info
            .hdr()
    );
    assert!(process(rt, &dest, &[Step::new(Tool::Resize)]).is_err());
    let out = process(rt, &dest, &[Step::new(Tool::Sdr)]).unwrap();
    assert_eq!(out.info.video().color_transfer, "bt709");
}
fn source(path: PathBuf) -> crate::shelf::Source {
    let s = crate::shelf::Source {
        path,
        directory: false,
        reference: Default::default(),
    };
    s.reference.remember(&s.path);
    s
}
#[test]
fn branches_batch_and_preview() {
    use Tool::*;
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let path = fixture(rt, d.path());
    let input = source(path.clone());
    let mut steps = [Resize, Watermark, Strip, Compress].map(Step::new);
    for (n, s) in steps.iter_mut().enumerate() {
        s.from = n.checked_sub(1)
    }
    steps[0].size = 192;
    let p = Progress::default();
    let report = batch::run(
        rt,
        vec![input.clone(), source(d.path().join("gone.mp4"))],
        &steps,
        &p,
    );
    assert!(report[1].error.is_some());
    assert!(report[0].error.is_none(), "{:?}", report[0].error);
    let out = &report[0].files[0];
    assert!(out.note.contains("1–4"));
    assert!(batch::output(&out.path));
    assert_eq!(out.after.dims(), (192, 108));
    assert!(!out.after.tags.contains_key("artist"));
    let frame = batch::preview(
        rt,
        &input,
        &steps[..2],
        &Progress {
            sample: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(frame.path.is_file());
    assert_eq!(frame.dims, (192, 108));
    steps[0].keep = true;
    steps[2].from = Some(0);
    let second = batch::run(rt, vec![input.clone()], &steps, &p);
    assert_eq!(second[0].files.len(), 3, "{:?}", second[0].error);
    assert!(second[0].files.iter().all(|f| f.after.dims() == (192, 108)));
    let mut preset = Library::default();
    preset.presets.insert("Example".into(), steps.to_vec());
    let saved: Library = serde_json::from_slice(&serde_json::to_vec(&preset).unwrap()).unwrap();
    assert_eq!(saved.presets["Example"], steps);
    let count = fs::read_dir(d.path()).unwrap().count();
    p.stop();
    assert_eq!(
        batch::run(rt, vec![input], &steps, &p)[0].error.as_deref(),
        Some(CANCEL)
    );
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), count);
}
#[test]
fn rejects_bigger_copies_and_preserves_subtitles() {
    let Some(rt) = rt() else { return };
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(rt, dir.path());
    let p = Progress::default();
    let mut low = Step::new(Tool::Convert);
    low.quality = 1;
    let tiny = process(rt, &path, &[low]).unwrap();
    let mut high = Step::new(Tool::Compress);
    high.quality = 100;
    let count = fs::read_dir(dir.path()).unwrap().count();
    let r = batch::run(rt, vec![source(tiny.path)], &[high], &p);
    eprintln!("no gain {:?}", r[0].error);
    assert!(
        r[0].error
            .as_ref()
            .is_some_and(|s| s.starts_with("video-no-win|"))
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), count);
    let subs = dir.path().join("subtitle.srt");
    fs::write(&subs, "1\n00:00:00,000 --> 00:00:01,000\nHello\n").unwrap();
    let mix = dir.path().join("tracks.mp4");
    let mut c = rt.command();
    c.arg("-i")
        .arg(&path)
        .arg("-i")
        .arg(subs)
        .args([
            "-map", "0", "-map", "0:a", "-map", "1", "-c", "copy", "-c:s", "mov_text",
        ])
        .arg(&mix);
    rt.encode(&mut c, &p).unwrap();
    let result = process(rt, &mix, &[Step::new(Tool::Resize)]).unwrap();
    assert_eq!(result.info.count("audio"), 2);
    assert_eq!(result.info.count("subtitle"), 1);
    let silent = process(rt, &mix, &[Step::new(Tool::Mute)]).unwrap();
    assert_eq!(silent.info.count("audio"), 0);
    assert_eq!(silent.info.count("subtitle"), 1);
    assert!(matches!(process(rt,&mix,&[Step::new(Tool::Speed)]),Err(e) if e==TRACKS));
    let mut incompatible = Step::new(Tool::Convert);
    incompatible.output = Codec::Vp9.into();
    assert!(process(rt, &mix, &[incompatible]).is_err());
}
#[test]
fn stop_a_live_child() {
    let Some(rt) = rt() else { return };
    let p = Progress::default();
    let stop = p.clone();
    let mut c = rt.command();
    c.args([
        "-re",
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=320x240:duration=20",
        "-f",
        "null",
        "-",
    ]);
    let thread = std::thread::spawn(move || {
        for _ in 0..100 {
            if stop.micros.load(Relaxed) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50))
        }
        stop.stop();
    });
    assert_eq!(rt.encode(&mut c, &p), Err(CANCEL.into()));
    thread.join().unwrap();
    assert!(p.micros.load(Relaxed) > 0);
}

#[test]
fn strip_resize_webm_respects_keep() {
    let Some(rt) = rt() else { return };
    if !rt.encoders.iter().any(|e| e.codec == Codec::Vp9) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let input = fixture(rt, dir.path());
    let original = fs::read(&input).unwrap();
    for keep in [false, true] {
        let mut steps = [Tool::Strip, Tool::Resize, Tool::Convert].map(Step::new);
        steps[0].keep = keep;
        steps[1].size = 160;
        steps[1].from = Some(0);
        steps[2].from = Some(1);
        steps[2].output = Codec::Vp9.into();
        let reports = batch::run(
            rt,
            vec![source(input.clone())],
            &steps,
            &Progress::default(),
        );
        let report = &reports[0];
        assert_eq!(report.error, None, "keep={keep}");
        assert_eq!(report.files.len(), 1 + usize::from(keep));
        for file in &report.files {
            assert!(
                !file
                    .after
                    .tags
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case("artist"))
            );
        }
        let output = report.files.last().unwrap();
        assert_eq!(output.after.container, Container::Webm);
        assert_eq!(output.after.codec(), Some(Codec::Vp9));
        assert_eq!(output.after.dims(), (160, 90));
    }
    assert_eq!(original, fs::read(input).unwrap());
}
