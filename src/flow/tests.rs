use super::*;
mod compression;
#[test]
fn rejects_broken_files_and_unrelated_data() {
    assert_eq!(inspect(b"%PDF-1.6 broken"), Err(INVALID));
    assert_eq!(inspect(b"not an image"), Err(UNSUPPORTED));
    assert_eq!(inspect(b"\x89PNG\r\n\x1a\n"), Err(INVALID));
}

use image::{
    ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
fn png(w: u32, h: u32, r: u8) -> Vec<u8> {
    let mut out = vec![];
    let data = [r, 25, 55, 0, r, 35, 70, 255].repeat((w * h / 2) as usize);
    PngEncoder::new(&mut out)
        .write_image(&data, w, h, image::ExtendedColorType::Rgba8)
        .unwrap();
    out
}
fn book(inputs: &[&[u8]]) -> Vec<u8> {
    let mut book = pdf::Book::new();
    for data in inputs {
        book.push(data, inspect(data).unwrap(), Options::default())
            .unwrap();
    }
    book.finish().unwrap()
}
#[test]
fn normalizes_exif_and_checks_alpha_and_all_three_encoders() {
    let mut jpg = vec![];
    let mut enc = JpegEncoder::new(&mut jpg);
    enc.set_exif_metadata(
        b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec(),
    )
    .unwrap();
    enc.write_image(&[44; 60], 5, 4, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert_eq!(inspect(&jpg), Ok(Kind::Image(Format::Jpeg, 4, 5)));
    let clean = pixels::process(&jpg, Strip, Options::default()).unwrap();
    assert_eq!(inspect(&clean), inspect(&jpg));
    assert_eq!(clean, jpg);
    for format in [Format::Jpeg, Format::Png, Format::Webp] {
        let out = pixels::process(
            &png(4, 4, 77),
            Convert,
            Options {
                format,
                ..Default::default()
            },
        )
        .unwrap();
        let p = image::load_from_memory(&out).unwrap().to_rgba8();
        if format == Format::Jpeg {
            assert!(p[(0, 0)][0] > 200)
        } else {
            assert_eq!(p[(0, 0)][3], 0)
        }
    }
}
#[test]
fn pages_stay_in_order_without_rasterizing_existing_documents() {
    let first = book(&[&png(2, 2, 2), &png(4, 2, 4)]);
    let existing = book(&[&png(6, 2, 6), &png(8, 2, 8), &png(10, 2, 10)]);
    let combined = book(&[&existing, &first]);
    let smaller = pdf::optimize(&combined).unwrap();
    assert!(smaller.len() <= combined.len());
    let (doc, count) = pdf::read(&smaller).unwrap();
    assert_eq!(count, 5);
    let widths: Vec<_> = doc
        .page_iter()
        .map(|id| {
            let page = doc.get_dictionary(id).unwrap();
            page.get(b"MediaBox").unwrap().as_array().unwrap()[2]
                .as_float()
                .unwrap() as u32
        })
        .collect();
    assert_eq!(widths, [6, 8, 10, 2, 4]);
    assert!(pdf::Book::new().finish().is_err());
}
use super::job::{Job, Progress};
use std::{fs, sync::atomic::Ordering::Relaxed};
fn source(path: PathBuf) -> Original {
    Original::scan(crate::shelf::Source {
        content: Default::default(),
        path,
        directory: false,
        reference: Default::default(),
    })
}
pub(super) fn setup(dir: &Path) -> Plan {
    let mut files = vec![];
    for (n, data) in [
        ("A.jpeg", png(10, 6, 24)),
        ("B.png", png(8, 6, 70)),
        (
            "Three.pdf",
            book(&[&png(6, 6, 44), &png(6, 6, 44), &png(6, 6, 44)]),
        ),
        ("readme.txt", b"unrelated".to_vec()),
    ] {
        let path = dir.join(n);
        fs::write(&path, data).unwrap();
        files.push(source(path));
    }
    Plan {
        files,
        steps: vec![],
    }
}
fn job(plan: Plan, dir: &Path) -> Job {
    Job {
        plan,
        destination: job::Destination::Flow {
            dir: dir.to_owned(),
            keep: false,
            replace: false,
        },
    }
}
#[test]
fn mixed_inputs_and_two_or_three_step_documents_consume_only_explicit_groups() {
    let d = tempfile::tempdir().unwrap();
    for resize in [false, true] {
        let mut plan = setup(d.path());
        if resize {
            plan.add(
                Resize,
                Options {
                    limit: 4,
                    ..Default::default()
                },
            );
        }
        plan.add(Images, Options::default());
        if resize {
            assert!(
                plan.steps[1]
                    .inputs
                    .iter()
                    .all(|i| i.producer() == Some(plan.steps[0].id))
            )
        }
        plan.add(Merge, Options::default());
        let merge = plan.steps.last_mut().unwrap();
        assert_eq!(merge.inputs.len(), 1);
        merge.inputs.push(plan.files[2].key);
        let preview = plan.preview();
        assert_eq!(
            preview.last().unwrap().as_ref().unwrap()[0].kind,
            Kind::Pdf(5)
        );
        let report = job(plan, d.path()).run(&Progress::default(), &[]);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.files.len(), 1);
        assert_eq!(
            inspect(&fs::read(&report.files[0].path).unwrap()),
            Ok(Kind::Pdf(5))
        );
        assert!(!d.path().join("Images.pdf").exists());
    }
}
#[test]
fn invalidation_tracks_exact_outputs_through_edits_and_reordering() {
    let d = tempfile::tempdir().unwrap();
    let mut p = setup(d.path());
    p.add(Resize, Options::default());
    p.add(Images, Options::default());
    p.steps[0].name = "New label".into();
    assert!(p.preview()[1].is_ok());
    p.steps[0].inputs.swap(0, 1);
    assert!(p.preview()[1].is_ok());
    p.steps[0].inputs.pop();
    assert_eq!(p.preview()[1].as_ref().unwrap_err(), &MISSING);
    p.steps[1].inputs.remove(0);
    assert_eq!(p.preview()[1].as_ref().unwrap()[0].kind, Kind::Pdf(1));
    p.steps.swap(0, 1);
    assert!(p.preview()[0].is_err());
    p.steps.remove(1);
    assert!(p.preview()[0].is_err());
    p.steps[0].inputs.clear();
    assert_eq!(p.preview()[0].as_ref().unwrap_err(), &EMPTY);
}
#[test]
fn recipes_rebind_groups_but_never_guess_a_partial_selection() {
    let d = tempfile::tempdir().unwrap();
    let mut p = setup(d.path());
    p.example(2, &Defaults::default());
    let mut other = setup(d.path());
    let file = d.path().join("media.json");
    recipes::Store::open(file.clone())
        .update(|lib| {
            lib.recipes.insert("album".into(), p.recipe());
        })
        .unwrap();
    let stored = fs::read_to_string(&file).unwrap();
    assert!(!stored.contains("A.jpeg") && !stored.contains(&format!("{:?}", p.files[0].key)));
    let lib = recipes::Store::open(file).library;
    other.load(&lib.recipes["album"]);
    assert_eq!(other.preview()[1].as_ref().unwrap()[0].kind, Kind::Pdf(5));
    p.steps[0].inputs.pop();
    other.load(&p.recipe());
    assert!(other.preview().iter().all(Result::is_err));
}
#[test]
fn changed_source_fails_shared_document_and_retry_rejects_replaced_input() {
    let d = tempfile::tempdir().unwrap();
    let mut p = setup(d.path());
    p.add(Images, Options::default());
    let original = &p.files[0].path;
    fs::rename(original, d.path().join("saved")).unwrap();
    fs::write(original, png(10, 6, 24)).unwrap();
    let task = job(p, d.path());
    for _ in 0..2 {
        let r = task.run(&Progress::default(), &[]);
        assert!(r.errors.iter().any(|e| e.2 == CHANGED));
        assert!(r.files.is_empty());
    }
    assert!(!d.path().join("Images.pdf").exists());
}
#[test]
fn independent_results_survive_collisions_cancellation_and_retry() {
    let d = tempfile::tempdir().unwrap();
    let mut p = setup(d.path());
    let child = d.path().join("other");
    fs::create_dir(&child).unwrap();
    let path = child.join("A.jpeg");
    fs::write(&path, png(4, 6, 20)).unwrap();
    p.files.push(source(path));
    p.add(Resize, Options::default());
    p.steps[0].name = "تصویر".into();
    let existing = d.path().join("تصویر - A.png");
    fs::write(&existing, "original").unwrap();
    let task = job(p, d.path());
    let cancel = Progress::default();
    cancel.cancel.store(true, Relaxed);
    assert!(task.run(&cancel, &[]).cancelled);
    fs::write(d.path().join("B.png"), "changed").unwrap();
    let first = task.run(&Progress::default(), &[]);
    assert_eq!(first.files.len(), 2);
    assert_ne!(first.files[0].path, first.files[1].path);
    assert_eq!(fs::read_to_string(existing).unwrap(), "original");
    assert_eq!(first.errors[0].2, CHANGED);
    fs::write(&first.files[0].path, "replaced").unwrap();
    fs::write(d.path().join("new.png"), png(2, 2, 20)).unwrap();
    let retry = task.run(&Progress::default(), &first.files);
    assert_eq!(retry.files.len(), 2);
    assert_ne!(retry.files[0].path, first.files[0].path);
    assert_eq!(retry.files[1].path, first.files[1].path);
    assert_eq!(
        fs::read_to_string(&first.files[0].path).unwrap(),
        "replaced"
    );
    assert!(fs::read_dir(d.path()).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".readydrop-")
    }));
}

#[test]
fn cancel_during_shared_document_does_not_publish_a_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let mut plan = Plan::default();
    let image = png(256, 256, 40);
    for n in 0..24 {
        let file = dir.path().join(format!("{n}.png"));
        fs::write(&file, &image).unwrap();
        plan.files.push(source(file));
    }
    plan.add(Images, Options::default());
    let task = job(plan, dir.path());
    let progress = Progress::default();
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| task.run(&progress, &[]));
        while progress.done.load(Relaxed) == 0 && !worker.is_finished() {
            std::thread::yield_now()
        }
        progress.cancel.store(true, Relaxed);
        let report = worker.join().unwrap();
        assert!(progress.done.load(Relaxed) > 0);
        assert!(report.cancelled && report.files.is_empty());
    });
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 24);
}

#[test]
fn defaults_are_scoped_and_unreadable_recipes_are_never_overwritten() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("flows.json");
    let mut store = recipes::Store::open(path.clone());
    let app = Options {
        limit: 900,
        ..Default::default()
    };
    store.update(|l| l.defaults.set(Resize, Some(app))).unwrap();
    let mut shelf = Defaults::default();
    shelf.set(Resize, Some(Options { limit: 400, ..app }));
    let restored = recipes::Store::open(path.clone()).library.defaults;
    assert_eq!(restored.effective(&shelf).get(Resize).limit, 400);
    shelf.set(Resize, None);
    assert_eq!(restored.effective(&shelf).get(Resize), app);
    fs::write(&path, "{").unwrap();
    assert!(recipes::Store::open(path.clone()).update(|_| {}).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "{");
}

#[test]
fn edited_tool_invalidates_previous_results_and_validates_relevant_fields_only() {
    let d = tempfile::tempdir().unwrap();
    let mut p = setup(d.path());
    p.add(Resize, Options::default());
    p.add(Images, Options::default());
    p.steps[0].tool = Convert;
    p.steps[0].options.quality = 0;
    assert!(p.preview()[0].is_ok());
    assert_eq!(p.preview()[1].as_ref().unwrap_err(), &MISSING);
    p.steps[0].options.format = Format::Jpeg;
    assert_eq!(p.preview()[0].as_ref().unwrap_err(), &"flow-quality-error");
}
#[test]
fn resize_preserves_primary_exif_and_normalizes_pixel_orientation() {
    use exif::{Field, In, Reader, Tag, Value, experimental::Writer};
    use std::io::Cursor;
    let fields = [
        (Tag::Orientation, Value::Short(vec![6])),
        (Tag::ImageWidth, Value::Long(vec![10])),
        (Tag::PixelYDimension, Value::Long(vec![8])),
        (Tag::Artist, Value::Ascii(vec![b"Studio".to_vec()])),
    ]
    .map(|(tag, value)| Field {
        tag,
        value,
        ifd_num: In::PRIMARY,
    });
    let mut writer = Writer::new();
    for f in &fields {
        writer.push_field(f);
    }
    let mut data = Cursor::new(Vec::new());
    writer.write(&mut data, true).unwrap();
    let mut jpg = Vec::new();
    let mut enc = JpegEncoder::new(&mut jpg);
    enc.set_exif_metadata(data.into_inner()).unwrap();
    enc.write_image(&[90; 240], 10, 8, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert_eq!(
        pixels::process(&jpg, Resize, Options::default()).unwrap(),
        jpg
    );
    let resized = pixels::process(
        &jpg,
        Resize,
        Options {
            limit: 5,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(inspect(&resized), Ok(Kind::Image(Format::Jpeg, 4, 5)));
    let metadata = Reader::new()
        .read_from_container(&mut Cursor::new(resized))
        .unwrap();
    for (tag, n) in [
        (Tag::Orientation, 1),
        (Tag::ImageWidth, 4),
        (Tag::PixelYDimension, 5),
    ] {
        assert_eq!(
            metadata
                .get_field(tag, In::PRIMARY)
                .unwrap()
                .value
                .get_uint(0),
            Some(n)
        );
    }
    assert!(
        matches!(&metadata.get_field(Tag::Artist,In::PRIMARY).unwrap().value,Value::Ascii(values) if values[0]==b"Studio")
    );
}

fn quick(paths: &[PathBuf], limit: u32, copy: bool) -> Job {
    let mut plan = Plan {
        files: paths.iter().cloned().map(source).collect(),
        steps: vec![],
    };
    plan.add(
        Resize,
        Options {
            limit,
            ..Default::default()
        },
    );
    Job {
        plan,
        destination: job::Destination::Quick(if copy {
            job::Delivery::Beside
        } else {
            job::Delivery::InPlace
        }),
    }
}

#[test]
fn quick_copies_beside_each_input_without_overwriting_or_repeating_successes() {
    let d = tempfile::tempdir().unwrap();
    let paths = ["a", "b"].map(|folder| {
        let dir = d.path().join(folder);
        fs::create_dir(&dir).unwrap();
        let path = dir.join("pic.png");
        fs::write(&path, png(10, 6, 30)).unwrap();
        path
    });
    let taken = paths[0].with_file_name("pic - Resized.png");
    fs::write(&taken, b"untouched").unwrap();
    let job = quick(&paths, 4, true);
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(&paths[1])
        .unwrap();
    lock.lock().unwrap();
    let first = job.run(&Progress::default(), &[]);
    assert_eq!(first.files.len(), 1);
    assert_eq!(first.errors.len(), 1);
    drop(lock);
    let second = job.run(&Progress::default(), &first.files);
    assert!(second.errors.is_empty(), "{:?}", second.errors);
    assert_eq!(second.files.len(), 2);
    assert_eq!(second.files[0].path, first.files[0].path);
    for (i, (path, output)) in paths.iter().zip(second.files).enumerate() {
        assert_eq!(output.path.parent(), path.parent());
        assert_eq!(fs::read(path).unwrap(), png(10, 6, 30));
        assert_eq!(
            inspect(&output.stamp.checked(&output.path).unwrap()),
            Ok(Kind::Image(Format::Png, 4, 2))
        );
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 3 - i);
    }
    assert_eq!(fs::read(taken).unwrap(), b"untouched");
}

#[test]
fn quick_updates_only_on_apply_and_skips_identical_bytes() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("a.png");
    let paths = std::slice::from_ref(&path);
    fs::write(&path, png(10, 6, 22)).unwrap();
    let (initial, bytes) = Stamp::read(&path, None).unwrap();
    let noop = quick(paths, 1280, false).run(&Progress::default(), &[]);
    assert_eq!(noop.files[0].stamp, initial);
    assert_eq!(initial.checked(&path).unwrap(), bytes);
    let task = quick(paths, 5, false);
    let p = Progress::default();
    p.cancel.store(true, Relaxed);
    assert!(task.run(&p, &[]).cancelled);
    assert_eq!(initial.checked(&path).unwrap(), bytes);
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    lock.lock().unwrap();
    assert!(task.run(&Progress::default(), &[]).files.is_empty());
    drop(lock);
    assert_eq!(initial.checked(&path).unwrap(), bytes);
    let changed = task.run(&Progress::default(), &[]);
    assert!(changed.errors.is_empty(), "{:?}", changed.errors);
    assert_eq!(changed.files[0].path, path);
    let modified = changed.files[0].stamp.checked(&path).unwrap();
    assert_eq!(inspect(&modified), Ok(Kind::Image(Format::Png, 5, 3)));
    let retry = task.run(&Progress::default(), &changed.files);
    assert!(retry.errors.is_empty());
    assert_eq!(retry.files[0].stamp, changed.files[0].stamp);
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
}

#[test]
fn quick_rejects_replaced_or_changed_inputs_and_never_updates_flow_originals() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("a.png");
    let paths = std::slice::from_ref(&path);
    let data = png(10, 6, 22);
    fs::write(&path, &data).unwrap();
    let mut task = quick(paths, 4, false);
    fs::rename(&path, d.path().join("old.png")).unwrap();
    fs::write(&path, &data).unwrap();
    assert!(task.run(&Progress::default(), &[]).files.is_empty());
    assert_eq!(fs::read(&path).unwrap(), data);
    task = quick(paths, 4, false);
    fs::write(&path, png(10, 6, 40)).unwrap();
    assert!(task.run(&Progress::default(), &[]).files.is_empty());
    task = quick(paths, 4, false);
    task.plan.add(Images, Options::default());
    assert!(task.run(&Progress::default(), &[]).files.is_empty());
    assert_eq!(fs::read(&path).unwrap(), png(10, 6, 40));
}

fn single_job(paths: &[PathBuf], tool: Tool, dest: job::Delivery) -> Job {
    let mut plan = Plan {
        files: paths.iter().cloned().map(source).collect(),
        steps: vec![],
    };
    plan.add(tool, Options::default());
    Job {
        plan,
        destination: job::Destination::Quick(dest),
    }
}
#[test]
fn same_kind_edits_commit_actual_content_and_preserve_noops() {
    let dir = tempfile::tempdir().unwrap();
    let mut pdf = book(&[&png(2, 2, 42)]);
    pdf.extend(vec![b' '; 16384]);
    let jpeg = metadata::tests::sample();
    for (tool, name, original) in [
        (Strip, "tags.jpg", jpeg.clone()),
        (Compress, "small.jpg", jpeg),
        (Optimize, "doc.pdf", pdf),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, &original).unwrap();
        let kind = inspect(&original).unwrap();
        let job = single_job(std::slice::from_ref(&path), tool, job::Delivery::InPlace);
        let r = job.run(&Progress::default(), &[]);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.files.len(), 1);
        assert!(!r.files[0].unchanged);
        let edited = fs::read(&path).unwrap();
        assert_ne!(original, edited);
        assert_eq!(inspect(&edited).unwrap(), kind);
        if tool == Strip {
            let again = single_job(std::slice::from_ref(&path), tool, job::Delivery::InPlace)
                .run(&Progress::default(), &[]);
            assert!(again.files[0].unchanged);
            assert_eq!(r.files[0].stamp, again.files[0].stamp);
        }
    }
}
#[test]
fn new_outputs_are_required_for_convert_and_documents_and_paths_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("flows.json");
    let store = recipes::Store::open(app.clone());
    let paths = ["red.png", "first.pdf", "second.pdf"].map(|file| dir.path().join(file));
    let image = png(4, 4, 43);
    fs::write(&paths[0], &image).unwrap();
    fs::write(&paths[1], book(&[&image, &image])).unwrap();
    fs::write(&paths[2], book(&[&image])).unwrap();
    for tool in [Images, Combine, Merge, Convert] {
        let mut job = single_job(&paths, tool, job::Delivery::InPlace);
        assert!(job.run(&Progress::default(), &[]).files.is_empty());
        let target = if tool.document() {
            job::Delivery::Results(store.results())
        } else {
            job::Delivery::Folder(dir.path().to_owned())
        };
        job.destination = job::Destination::Quick(target);
        let report = job.run(&Progress::default(), &[]);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.files.len(), 1);
        let file = &report.files[0];
        let kind = inspect(&fs::read(&file.path).unwrap()).unwrap();
        if tool.document() {
            assert_eq!(file.replace, None);
            assert_eq!(
                kind,
                Kind::Pdf(match tool {
                    Images => 1,
                    Merge => 3,
                    _ => 4,
                })
            );
            assert_eq!(file.path.parent().unwrap(), store.results());
        } else {
            assert!(file.replace.is_some());
            assert_eq!(file.path, dir.path().join("red - Converted.webp"));
            assert_eq!(kind, Kind::Image(Format::Webp, 4, 4));
        }
        let second = job.run(&Progress::default(), &[]);
        assert_ne!(second.files[0].path, file.path);
        assert_eq!(fs::read(&paths[0]).unwrap(), image);
    }
    drop(store);
    let restored = recipes::Store::open(app);
    assert_eq!(fs::read_dir(restored.results()).unwrap().count(), 6);
    let single = single_job(
        &paths[..2],
        Merge,
        job::Delivery::Results(restored.results()),
    );
    assert_eq!(
        single.run(&Progress::default(), &[]).errors[0].2,
        "flow-merge-minimum"
    );
}
#[test]
fn legacy_strip_removes_all_supported_categories_without_reencoding() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flows.json");
    let options = serde_json::json!({
        "axis":"Long", "limit":1280, "upscale":false, "format":"Webp", "quality":85,
        "best":true, "black":false, "page":"Auto", "fit":"Contain", "margin":0
    });
    let legacy = serde_json::json!({
        "defaults": {"flow-strip": options},
        "recipes": {"Clean": [{
            "id":"7110d813-01b7-4593-99e9-ac19d13e820a", "name":"Clean",
            "tool":"Strip", "options":options, "rules":[{"All":null}]
        }]}
    });
    fs::write(&path, legacy.to_string()).unwrap();
    let mut store = recipes::Store::open(path.clone());
    let jpeg = metadata::tests::sample();
    let input = dir.path().join("input.jpg");
    fs::write(&input, &jpeg).unwrap();
    let mut plan = Plan {
        files: vec![source(input)],
        ..Default::default()
    };
    plan.load(&store.library.recipes["Clean"]);
    assert_eq!(plan.steps[0].options.metadata.0, [true; 8]);
    assert_eq!(store.library.defaults.get(Strip).metadata.0, [true; 8]);
    let report = job(plan, dir.path()).run(&Progress::default(), &[]);
    assert!(report.errors.is_empty());
    let clean = fs::read(&report.files[0].path).unwrap();
    metadata::tests::assert_all_categories_removed(&clean);
    metadata::tests::assert_scan_preserved(&jpeg, &clean);

    let fresh = Defaults::default().get(Strip);
    assert_eq!(
        fresh.metadata.0,
        [true, true, true, true, false, false, false, false]
    );
    store
        .update(|lib| lib.defaults.set(Strip, Some(fresh)))
        .unwrap();
    let reloaded = recipes::Store::open(path);
    assert_eq!(reloaded.library.defaults.get(Strip), fresh);
    let mut plan = Plan::default();
    plan.load(&reloaded.library.recipes["Clean"]);
    assert_eq!(plan.steps[0].options.metadata.0, [true; 8]);
}

#[test]
fn retry_into_alternate_directory_only_writes_failed_files() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["a.png", "b.png"].map(|name| dir.path().join(name));
    for path in &paths {
        fs::write(path, png(8, 6, 42)).unwrap();
    }
    let mut job = single_job(&paths, Convert, job::Delivery::Beside);
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&paths[1])
        .unwrap();
    lock.lock().unwrap();
    let first = job.run(&Progress::default(), &[]);
    assert_eq!((first.files.len(), first.errors.len()), (1, 1));
    drop(lock);
    let dest = dir.path().join("chosen");
    job.destination = job::Destination::Quick(job::Delivery::Folder(dest.clone()));
    let failed = job.run(&Progress::default(), &first.files);
    assert_eq!(failed.errors[0].2, "flow-write");
    fs::create_dir(&dest).unwrap();
    let retry = job.run(&Progress::default(), &failed.files);
    assert!(retry.errors.is_empty());
    assert_eq!(retry.files.len(), 2);
    assert_eq!(retry.files[0].path, first.files[0].path);
    assert_eq!(retry.files[1].path.parent(), Some(dest.as_path()));
    assert_eq!(fs::read_dir(dest).unwrap().count(), 1);
}

#[test]
fn optimized_document_without_savings_is_reported_as_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.pdf");
    let mut data = book(&[&png(6, 4, 0)]);
    for _ in 0..3 {
        data = pdf::optimize(&data).unwrap();
    }
    fs::write(&path, &data).unwrap();
    let job = single_job(
        std::slice::from_ref(&path),
        Optimize,
        job::Delivery::InPlace,
    );
    let report = job.run(&Progress::default(), &[]);
    assert!(report.files[0].unchanged);
    assert_eq!(fs::read(&path).unwrap(), data);
}
#[test]
fn quick_output_checks_ownership_of_selected_inputs_and_absolute_paths() {
    use job::Delivery::*;
    let dir = tempfile::tempdir().unwrap();
    let mut plan = setup(dir.path());
    plan.files[0].managed = true;
    plan.add(
        Resize,
        Options {
            limit: 4,
            ..Default::default()
        },
    );
    let original = fs::read(&plan.files[0].path).unwrap();
    let reject = |plan: &Plan, delivery| {
        let job = Job {
            plan: plan.clone(),
            destination: job::Destination::Quick(delivery),
        };
        let report = job.run(&Progress::default(), &[]);
        assert!(report.files.is_empty());
        assert_eq!(report.errors, [(0, String::new(), INVALID)]);
    };
    for delivery in [
        InPlace,
        Beside,
        Results("relative".into()),
        Folder("relative".into()),
    ] {
        reject(&plan, delivery);
    }
    plan.steps[0].inputs = vec![plan.files[1].key];
    reject(&plan, Results(dir.path().into()));
    assert_eq!(fs::read(&plan.files[0].path).unwrap(), original);
}
