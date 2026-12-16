use super::*;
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
    use image::ImageDecoder;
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
    assert!(
        image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(clean))
            .unwrap()
            .exif_metadata()
            .unwrap()
            .is_none()
    );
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
        dir: dir.to_owned(),
        keep: false,
        replace: false,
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
