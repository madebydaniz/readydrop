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
