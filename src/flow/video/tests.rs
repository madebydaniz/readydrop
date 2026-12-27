use super::super::job::Delivery;
use super::*;
use crate::shelf::Source;
mod retry;

#[gpui::test]
fn quitting_cancels_video_and_waits_for_staging_cleanup(cx: &mut gpui::TestAppContext) {
    let app = cx.new_app();
    let progress = Progress::default();
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().to_owned();
    let task = app.update(|cx| {
        progress.spawn(cx, move |p| {
            let _scratch = scratch;
            assert!(p.check().is_err());
        })
    });
    assert!(path.exists());
    app.quit();
    assert!(progress.check().is_err());
    assert!(!path.exists());
    drop(task);
}

fn plan_for(files: Vec<Source>, steps: &[Step]) -> Plan {
    let mut plan = Plan {
        files: files
            .into_iter()
            .map(|f| adapter::Clip::new(f, true))
            .collect(),
        steps: vec![],
    };
    for step in steps {
        plan.append(step.clone());
    }
    plan
}
fn run(rt: &Runtime, files: Vec<Source>, steps: &[Step], p: &Progress) -> Vec<batch::Report> {
    batch::run(
        rt,
        plan_for(files, steps).tasks().unwrap(),
        &Delivery::Beside,
        p,
        vec![],
    )
}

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
    if crate::platform::resources::installed_test() {
        assert_eq!(rt.encoders.len(), 4, "{:?}", rt.encoders);
    }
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
        content: Default::default(),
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
    steps[0].size = 192;
    let p = Progress::default();
    let report = run(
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
    let mut plan = plan_for(vec![input.clone()], &steps);
    plan.steps[2].inputs = plan.steps[1].inputs.clone();
    assert_eq!(plan.validate(), Err("flow-missing".into()));
    plan.steps[3].inputs = plan
        .choices(3, Tool::Compress)
        .iter()
        .filter(|i| i.stage == Some(2))
        .map(|i| i.key)
        .collect();
    let second = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, vec![]);
    assert_eq!(second[0].files.len(), 3, "{:?}", second[0].error);
    assert!(second[0].files.iter().all(|f| f.after.dims() == (192, 108)));
    let mut preset = Library::default();
    preset.presets.insert("Example".into(), plan.recipe());
    let saved: Library = serde_json::from_slice(&serde_json::to_vec(&preset).unwrap()).unwrap();
    let expected = plan.steps.clone();
    plan.load(&saved.presets["Example"]);
    assert_eq!(plan.steps, expected);
    let count = fs::read_dir(d.path()).unwrap().count();
    p.stop();
    assert_eq!(
        run(rt, vec![input], &steps, &p)[0].error.as_deref(),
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
    let r = run(rt, vec![source(tiny.path)], &[high], &p);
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
        steps[2].output = Codec::Vp9.into();
        let reports = run(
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
        eprintln!(
            "strip resize keep={keep}: {:?} {:?} {:?}, {} published",
            output.after.container,
            output.after.codec(),
            output.after.dims(),
            report.files.len()
        );
    }
    assert_eq!(original, fs::read(input).unwrap());
}

#[test]
fn independent_inputs_subsets_and_output_identity() {
    let Some(rt) = rt() else {
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let a = fixture(rt, d.path());
    let b = d.path().join("b.mp4");
    fs::copy(&a, &b).unwrap();
    let mut resize = Step::new(Tool::Resize);
    resize.size = 160;
    let mut plan = plan_for(
        vec![source(a.clone()), source(b.clone())],
        &[resize, Step::new(Tool::Mute)],
    );
    let a_key = plan.files[0].key;
    let b_key = plan.files[1].key;
    let b_output = plan.steps[1].inputs[1];
    plan.steps[0].inputs = vec![a_key];
    plan.steps[1].inputs = vec![b_key];
    let jobs = plan.tasks().unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].steps[0].tool, Tool::Resize);
    assert_eq!(jobs[1].steps[0].tool, Tool::Mute);
    assert_eq!(plan.sample(1).unwrap().0.path, b);
    let p = Progress::default();
    let out = batch::run(rt, jobs, &Delivery::Beside, &p, vec![]);
    assert_eq!(out[0].files[0].after.dims(), (160, 90));
    assert_eq!(out[0].files[0].after.count("audio"), 1);
    assert_eq!(out[1].files[0].after.dims(), (320, 180));
    assert_eq!(out[1].files[0].after.count("audio"), 0);
    plan.steps[0].inputs = vec![b_key, a_key];
    plan.steps[1].inputs = vec![b_output, a_key];
    let tasks = plan.tasks().unwrap();
    assert_eq!(tasks[1].links[1].from, Some(0));
    assert!(tasks[0].links[1].from.is_none());
    let sample = plan.sample(1).unwrap();
    assert_eq!(sample.0.path, b);
    assert_eq!(sample.1.len(), 2);
    let out = batch::run(rt, tasks, &Delivery::Beside, &p, vec![]);
    assert_eq!(out[0].files.len(), 1);
    assert_eq!(out[0].files[0].after.dims(), (320, 180));
    assert_eq!(out[1].files[0].after.dims(), (160, 90));
    assert_eq!(out[1].files[0].after.count("audio"), 0);
    let recipe = plan.recipe();
    assert!(!recipe.automatic());
    plan.load(&recipe);
    assert_eq!(plan.validate(), Err("flow-missing".into()));
    let mut gif = plan_for(vec![source(a)], &[Step::new(Tool::Gif)]);
    gif.append(Step::new(Tool::Strip));
    assert!(
        gif.choices(1, Tool::Strip)
            .iter()
            .all(|i| i.stage.is_none())
    );
    gif.steps[0].tool = Tool::Convert;
    gif.steps[0].output = Codec::Vp9.into();
    assert!(
        gif.choices(1, Tool::Strip)
            .iter()
            .all(|i| i.stage.is_none())
    );
}

#[test]
fn legacy_video_recipe_loads_rebinds_and_round_trips() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("flows.json");
    let mut old = Vec::new();
    for (tool, from) in [
        (Tool::Resize, None),
        (Tool::Crop, Some(0)),
        (Tool::Mute, Some(0)),
    ] {
        let mut row = serde_json::to_value(Step::new(tool)).unwrap();
        row.as_object_mut().unwrap().remove("id");
        row["from"] = serde_json::json!(from);
        old.push(row);
    }
    let mut json = serde_json::json!({"defaults":{},"recipes":{},"video":{"presets":{"Old":old},"shelf":"Old","folder":null}});
    fs::write(&file, json.to_string()).unwrap();
    let mut store = super::super::recipes::Store::open(file.clone());
    assert!(!store.unreadable);
    let mut plan = plan_for(
        vec![
            source(d.path().join("a.mp4")),
            source(d.path().join("b.mp4")),
        ],
        &[],
    );
    plan.load(&store.library.video.presets["Old"]);
    let expected = plan.steps.clone();
    for task in plan.tasks().unwrap() {
        assert_eq!(task.links[1].from, Some(0));
        assert_eq!(task.links[2].from, Some(0));
    }
    store.update(|_| {}).unwrap();
    let current: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(current["video"]["presets"]["Old"]["version"], 2);
    let saved = super::super::recipes::Store::open(file.clone());
    assert_eq!(saved.library.video.shelf.as_deref(), Some("Old"));
    plan.load(&saved.library.video.presets["Old"]);
    assert_eq!(plan.steps, expected);
    json["video"]["presets"]["Old"][0]["from"] = serde_json::json!(1);
    fs::write(&file, json.to_string()).unwrap();
    assert!(super::super::recipes::Store::open(file).unreadable);
}

#[gpui::test]
fn second_publication_failure_or_cancel_keeps_first_and_retry_is_unique(
    cx: &mut gpui::TestAppContext,
) {
    let Some(rt) = rt() else {
        return;
    };
    for cancel in [false, true] {
        let d = tempfile::tempdir().unwrap();
        let path = fixture(rt, d.path());
        let bytes = fs::read(&path).unwrap();
        let mut first = Step::new(Tool::Strip);
        first.keep = true;
        let plan = plan_for(vec![source(path.clone())], &[first, Step::new(Tool::Mute)]);
        let (owner, w) = cx.add_window_view(crate::ShelfWindow::new);
        w.update(|_, cx| owner.update(cx, |v, _| v.shelf.add(std::slice::from_ref(&path))));
        let p = Progress::default();
        let reports = batch::execute(rt, plan.tasks().unwrap(), &p, vec![], |src, item, n| {
            if n == 1 {
                if cancel {
                    p.stop();
                } else {
                    return Err("flow-write".into());
                }
            }
            batch::save(src, item, n, &p, &Delivery::Beside)
        });
        assert_eq!(reports[0].files.len(), 1);
        assert_eq!(
            reports[0].error.as_deref(),
            Some(if cancel { CANCEL } else { "flow-write" })
        );
        let first = reports[0].files[0].path.clone();
        let publish = |reports: &[batch::Report], w: &mut gpui::Window, cx: &mut gpui::App| {
            let delivery = ui::publications(reports, false);
            assert_eq!(delivery.files.len(), 1);
            owner.update(cx, |v, cx| {
                delivery.publish(super::super::ui::quick::Show::Current, v, w, cx)
            })
        };
        w.update(|w, cx| {
            publish(&reports, w, cx);
            assert_eq!(owner.read(cx).shelf.selection_count(), 1);
        });
        let reports = batch::run(
            rt,
            plan.tasks().unwrap(),
            &Delivery::Beside,
            &Progress::default(),
            reports,
        );
        assert_eq!(reports[0].error, None);
        assert_eq!(reports[0].files.len(), 2);
        assert_eq!(reports[0].files[0].path, first);
        w.update(|w, cx| {
            publish(&reports, w, cx);
            let shelf = &owner.read(cx).shelf;
            assert_eq!(shelf.selection_count(), 2);
            assert_eq!(shelf.items.len(), 3);
            assert!(shelf.items.iter().any(|i| i.path == first && i.selected));
        });
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 3);
        assert_eq!(bytes, fs::read(path).unwrap());
    }
}
