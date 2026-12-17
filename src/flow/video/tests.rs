use super::*;
fn rt() -> Option<&'static Runtime> {
    match Runtime::get() {
        Ok(r) => Some(r),
        Err(e) if std::env::var_os("RD_VIDEO_TEST").is_none() => {
            eprintln!("FFmpeg runtime unavailable: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}
fn fixture(rt: &Runtime, dir: &Path) -> PathBuf {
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
        let r = process(rt, &path, &[s.clone()]).unwrap();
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
    let r = process(rt, &path, &[s.clone()]).unwrap();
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
        let out = process(rt, &path, &[s.clone()]).unwrap();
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
