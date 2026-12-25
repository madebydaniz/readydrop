use super::*;
use crate::flow::ui::{
    install,
    preferences::{Group, Tools},
};
use gpui::{Entity, TestAppContext, WindowHandle};

fn open_video(
    cx: &mut TestAppContext,
    path: &Path,
    tool: Option<Tool>,
) -> (WindowHandle<ShelfWindow>, Entity<Panel>) {
    let h = cx.add_window(ShelfWindow::new);
    h.update(cx, |s, w, cx| {
        s.shelf.add(&[path.to_owned()]);
        open(s, tool, w, cx)
    })
    .unwrap();
    cx.run_until_parked();
    let panel = h.update(cx, |v, _, _| v.panel::<Panel>()).unwrap();
    (h, panel)
}

fn read(p: &Entity<Panel>, cx: &TestAppContext) -> Encoding {
    p.read_with(cx, |v, _| Encoding::from_step(v.step()))
}

fn check_args(s: &Step, encoder: &str, expected: &[&str]) {
    let mut cmd = std::process::Command::new("ffmpeg");
    engine::rate(&mut cmd, encoder, s, false, None);
    let args: Vec<_> = cmd.get_args().map(|x| x.to_str().unwrap()).collect();
    eprintln!("{} {}", s.tool.label(), args.join(" "));
    for flag in expected.as_chunks::<2>().0 {
        assert!(args.windows(2).any(|p| p == flag), "{args:?}");
    }
}

#[gpui::test]
fn live_video_defaults_drive_preview_workflow_encoder_and_real_output(cx: &mut TestAppContext) {
    let Some(rt) = super::super::tests::rt() else {
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let file = super::super::tests::fixture(rt, d.path());
    let original = fs::read(&file).unwrap();
    let path = d.path().join("flows.json");
    cx.update(|cx| install(cx, path.clone()));
    let settings = cx.new(|cx| Tools::settings(Group::Video, cx));
    let (owner, quick) = open_video(cx, &file, Some(Tool::Convert));
    let (_, manual) = open_video(cx, &file, Some(Tool::Convert));
    let (_, preset) = open_video(cx, &file, None);
    let (compress_owner, compress) = open_video(cx, &file, Some(Tool::Compress));
    let factory = Encoding::factory(Tool::Convert);
    assert_eq!(read(&quick, cx), factory);
    // An explicit choice can equal the factory value.
    manual.update(cx, |v, cx| v.set_encoding(factory, cx));
    let recipe = quick.read_with(cx, |v, _| v.plan.recipe());
    preset.update(cx, |v, cx| {
        v.load_preset(&recipe);
        v.edit(0, cx)
    });
    let convert = Encoding {
        output: Some(Codec::Vp9.into()),
        quality: 61,
        effort: Effort::Fast,
        hardware: false,
    };
    let shrink = Encoding {
        output: None,
        quality: 42,
        effort: Effort::Small,
        hardware: false,
    };
    settings.update(cx, |v, cx| {
        v.save_video(convert, cx);
        v.select_video(Tool::Compress, cx);
        v.save_video(shrink, cx);
    });
    cx.run_until_parked();
    assert_eq!(read(&quick, cx), convert);
    assert_eq!(read(&manual, cx), factory);
    assert_eq!(read(&preset, cx), factory);
    assert_eq!(read(&compress, cx), shrink);
    let loaded = Store::open(path);
    assert_eq!(loaded.library.video.encoding(Tool::Convert), Some(convert));
    assert_eq!(loaded.library.video.encoding(Tool::Compress), Some(shrink));
    let (_, flow) = open_video(cx, &file, None);
    let task = flow.update(cx, |v, cx| {
        v.add(Tool::Convert, cx);
        let id = v.step().id;
        assert_eq!(Encoding::from_step(v.step()), convert);
        v.add(Tool::Compress, cx);
        assert_ne!(v.step().id, id);
        assert_eq!(Encoding::from_step(v.step()), shrink);
        v.plan.tasks().unwrap().remove(0)
    });
    check_args(
        &task.steps[0],
        "libvpx-vp9",
        &["-crf", "30", "-cpu-used", "6"],
    );
    check_args(
        &task.steps[1],
        "libx264",
        &["-crf", "29", "-preset", "slow"],
    );
    quick.update(cx, |v, cx| {
        let (_, chain) = v.plan.sample(0).unwrap();
        assert_eq!(Encoding::from_step(&chain[0]), convert);
        check_args(&chain[0], "libvpx-vp9", &["-crf", "30", "-cpu-used", "6"]);
        v.preview(cx);
    });
    cx.run_until_parked();
    owner
        .update(cx, |_, w, cx| {
            quick.update(cx, |v, cx| {
                assert_eq!(v.frames.len(), 1, "{:?}", v.note);
                v.start(false, w, cx);
                assert!(v.page == Page::Run);
            })
        })
        .unwrap();
    settings.update(cx, |v, cx| {
        v.select_video(Tool::Convert, cx);
        v.save_video(factory, cx);
    });
    cx.run_until_parked();
    assert_eq!(read(&quick, cx), convert);
    let output = quick.read_with(cx, |v, _| {
        assert!(v.page == Page::Results);
        let report = &v.report[0];
        assert!(report.error.is_none(), "{:?}", report.error);
        report.files[0].path.clone()
    });
    let info = rt.probe(&output, &Progress::default()).unwrap();
    assert_eq!(info.container, Container::Webm);
    assert_eq!(info.codec(), Some(Codec::Vp9));
    eprintln!(
        "Quick Convert verified {:?} {:?} {} bytes",
        info.container,
        info.codec(),
        info.bytes
    );
    assert_eq!(fs::read(&file).unwrap(), original);
    compress_owner
        .update(cx, |_, w, cx| {
            compress.update(cx, |v, cx| v.start(false, w, cx));
        })
        .unwrap();
    cx.run_until_parked();
    let reduced = compress.read_with(cx, |v, _| {
        let report = &v.report[0];
        assert!(report.error.is_none(), "{:?}", report.error);
        report.files[0].path.clone()
    });
    let compressed = rt.probe(&reduced, &Progress::default()).unwrap();
    assert_eq!(compressed.codec(), Some(Codec::H264));
    assert_eq!(compressed.container, Container::Mp4);
    assert!(compressed.bytes < original.len() as u64);
    assert_eq!(fs::read(&file).unwrap(), original);
    eprintln!(
        "Quick Compress verified H264 quality 42 Small {} -> {} bytes",
        original.len(),
        compressed.bytes
    );
    let latest = Encoding {
        quality: 88,
        ..factory
    };
    settings.update(cx, |v, cx| v.save_video(latest, cx));
    cx.run_until_parked();
    quick.update(cx, |v, cx| {
        let retry = v.plan.tasks().unwrap();
        assert_eq!(Encoding::from_step(&retry[0].steps[0]), convert);
        v.edit(0, cx);
        let next = v.plan.tasks().unwrap();
        assert_eq!(Encoding::from_step(&next[0].steps[0]), latest);
        check_args(
            &next[0].steps[0],
            "libx264",
            &["-crf", "14", "-preset", "medium"],
        );
    });
    assert_eq!(Encoding::from_step(&task.steps[0]), convert);
    flow.update(cx, |v, _| {
        assert_eq!(Encoding::from_step(&v.plan.steps[0]), latest);
        assert_eq!(Encoding::from_step(&v.plan.steps[1]), shrink);
    });
}

#[test]
fn video_defaults_migrate_without_changing_automation_or_stored_recipes() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("flows.json");
    let source = Source {
        path: d.path().join("example.mp4"),
        directory: false,
        reference: Default::default(),
        content: Default::default(),
    };
    let mut plan = Plan {
        files: vec![Clip::new(source.clone(), true)],
        steps: vec![],
    };
    plan.append(Step::new(Tool::Convert));
    let old = serde_json::json!({"defaults":{},"recipes":{},"video":{"presets":{"A":plan.recipe()},"shelf":"A","folder":["A", d.path()]}});
    fs::write(&path, old.to_string()).unwrap();
    let mut store = Store::open(path.clone());
    assert!(!store.unreadable);
    let lib = &store.library.video;
    let queued = lib.presets["A"].task(source.clone()).unwrap();
    let convert = lib.encoding(Tool::Convert).unwrap();
    let compress = lib.encoding(Tool::Compress).unwrap();
    assert_eq!(
        convert,
        Encoding {
            output: Some(Codec::H264.into()),
            quality: 75,
            effort: Effort::Balanced,
            hardware: false
        }
    );
    assert_eq!(
        compress,
        Encoding {
            output: None,
            ..convert
        }
    );
    assert!(lib.encoding(Tool::Fit).is_none());
    let custom = Encoding {
        quality: 33,
        ..compress
    };
    store
        .update(|l| {
            l.video.set_encoding(Tool::Compress, custom);
            l.video.set_encoding(
                Tool::Convert,
                Encoding {
                    hardware: true,
                    quality: 92,
                    ..convert
                },
            )
        })
        .unwrap();
    store
        .update(|l| {
            l.video
                .set_encoding(Tool::Convert, Encoding::factory(Tool::Convert))
        })
        .unwrap();
    let next = Store::open(path.clone());
    assert!(!next.unreadable);
    assert_eq!(next.library.video.encoding(Tool::Compress), Some(custom));
    assert_eq!(next.library.video.encoding(Tool::Convert), Some(convert));
    let json: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    for key in ["shelf", "folder", "presets"] {
        assert_eq!(json["video"][key], old["video"][key]);
    }
    let defaults = &json["video"]["defaults"];
    assert!(defaults["compress"].get("output").is_none());
    for key in ["id", "inputs", "keep"] {
        assert!(!defaults.to_string().contains(&format!("\"{key}\"")));
    }
    let after = next.library.video.presets["A"].task(source).unwrap();
    assert_eq!(queued.steps, after.steps);
}

#[test]
fn encoders_are_filtered_by_actual_capabilities_and_validate_pairs() {
    let codecs = [runtime::Encoder {
        codec: Codec::Hevc,
        software: "libx265",
        hardware: Some("hevc_qsv"),
    }];
    let h264 = Encoding::factory(Tool::Convert);
    assert!(!h264.available(&codecs));
    assert!(!h264.accelerated(&codecs));
    let hevc = Encoding {
        output: Some(Codec::Hevc.into()),
        ..h264
    };
    assert!(hevc.available(&codecs) && hevc.accelerated(&codecs));
    assert!(!hevc.accelerated(&[]));
    assert!(Encoding::factory(Tool::Compress).accelerated(&codecs));
    assert!(!Encoding { quality: 0, ..hevc }.valid(Tool::Convert));
    assert!(
        !Encoding {
            quality: 101,
            ..hevc
        }
        .valid(Tool::Convert)
    );
    assert!(
        !Encoding {
            output: Some(Output {
                codec: Codec::Hevc,
                container: Container::Webm
            }),
            ..hevc
        }
        .valid(Tool::Convert)
    );
    assert!(!hevc.valid(Tool::Compress));
}
