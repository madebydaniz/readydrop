use super::*;
use job::{Delivery, Destination};

pub(super) fn jpeg(quality: u8) -> Vec<u8> {
    let pixels = (0..256 * 256 * 3)
        .map(|x: u32| x.wrapping_mul(2654435761).rotate_left(11) as u8)
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(&pixels, 256, 256, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

#[test]
fn compress_preserves_exact_input_until_strictly_smaller() {
    let dir = tempfile::tempdir().unwrap();
    let low = jpeg(25);
    let webp = pixels::process(&png(48, 36, 120), Convert, Options::default()).unwrap();
    let mut tagged = Vec::new();
    let mut writer = image::codecs::webp::WebPEncoder::new_lossless(&mut tagged);
    writer
        .set_exif_metadata(b"II\x2a\0\x08\0\0\0\0\0\0\0\0\0".to_vec())
        .unwrap();
    writer
        .write_image(&[80; 60], 5, 4, image::ExtendedColorType::Rgb8)
        .unwrap();
    let normal = pixels::process(&png(48, 36, 120), Compress, Options::default()).unwrap();
    for (name, original, gain) in [
        ("low.jpg", low, false),
        ("small.jpg", metadata::tests::sample(), false),
        ("large.jpg", jpeg(100), true),
        ("equal.webp", webp, false),
        ("tagged.webp", tagged, false),
        ("best.png", normal, false),
        ("fast.png", png(720, 340, 20), true),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, &original).unwrap();
        let candidate = pixels::process(&original, Compress, Options::default()).unwrap();
        assert_eq!(candidate.len() < original.len(), gain, "{name}");
        let expected = if gain { &candidate } else { &original };
        for dest in [
            Delivery::Beside,
            Delivery::Folder(dir.path().into()),
            Delivery::InPlace,
        ] {
            let task = single_job(std::slice::from_ref(&path), Compress, dest.clone());
            let prior = &task.plan.files[0].info.as_ref().unwrap().0;
            let report = task.run(&Progress::default(), &[]);
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            assert_eq!(report.files.len(), 1);
            let file = &report.files[0];
            eprintln!(
                "{name} {dest:?} input={} attempted={} final={} unchanged={}",
                original.len(),
                candidate.len(),
                file.after,
                file.unchanged
            );
            assert_eq!(file.before, original.len() as u64);
            assert_eq!(file.attempted, Some(candidate.len() as u64));
            assert_eq!(file.after, expected.len() as u64);
            assert_eq!(file.unchanged, !gain);
            assert_eq!(file.path == path, dest == Delivery::InPlace);
            let saved = file.stamp.checked(&file.path).unwrap();
            assert_eq!(&saved, expected);
            assert_eq!(inspect(&saved).unwrap(), inspect(&original).unwrap());
            if !gain || dest != Delivery::InPlace {
                assert_eq!(prior.checked(&path).unwrap(), original);
            }
        }
    }
}

#[test]
fn retained_no_gain_preserves_converted_or_stripped_bytes() {
    let d = tempfile::tempdir().unwrap();
    for edit in [Convert, Strip] {
        let mut src = jpeg(25);
        if edit == Strip {
            let xml =
                b"http://ns.adobe.com/xap/1.0/\0<x xmlns:a='urn:test' a:GPSLongitude='sample'/>";
            let len = (xml.len() as u16 + 2).to_be_bytes();
            src.splice(2..2, [&[255, 225][..], &len, xml].concat());
        }
        let path = d.path().join("before.jpg");
        fs::write(&path, &src).unwrap();
        let edited = pixels::process(&src, edit, Options::default()).unwrap();
        assert_ne!(src, edited);
        let mut plan = Plan {
            files: vec![source(path.clone())],
            steps: vec![],
        };
        plan.add(edit, Options::default());
        plan.add(Compress, Options::default());
        let report = job(plan, d.path()).run(&Progress::default(), &[]);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.files.len(), 1);
        let file = &report.files[0];
        assert!(file.unchanged);
        assert_eq!(file.before, edited.len() as u64);
        assert!(fs::read(&file.path).unwrap() == edited);
        assert!(fs::read(path).unwrap() == src);
    }
}

#[test]
fn equal_length_different_jpeg_is_never_replaced() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("equal.jpg");
    let mut src = Vec::new();
    JpegEncoder::new_with_quality(&mut src, Options::default().quality)
        .write_image(&[128; 16 * 16 * 3], 16, 16, image::ExtendedColorType::Rgb8)
        .unwrap();
    // Alter an unused AC quantizer in a flat image, leaving its metadata intact.
    let table = src.windows(2).position(|v| v == [255, 219]).unwrap();
    src[table + 6] += 1;
    let candidate = pixels::process(&src, Compress, Options::default()).unwrap();
    assert_ne!(candidate, src);
    assert_eq!(candidate.len(), src.len());
    fs::write(&path, &src).unwrap();
    let task = single_job(std::slice::from_ref(&path), Compress, Delivery::InPlace);
    let r = task.run(&Progress::default(), &[]);
    let f = &r.files[0];
    assert_eq!(f.before, f.after);
    assert_eq!(f.attempted, Some(f.before));
    assert!(f.unchanged);
    assert_eq!(
        task.plan.files[0]
            .info
            .as_ref()
            .unwrap()
            .0
            .checked(&path)
            .unwrap(),
        src
    );
}

#[test]
fn compress_compares_the_immediate_step_and_continues() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("input.jpg");
    let src = jpeg(100);
    fs::write(&path, &src).unwrap();
    for keep in [true, false] {
        let mut plan = Plan {
            files: vec![source(path.clone())],
            steps: vec![],
        };
        let resize = Options {
            limit: 96,
            quality: 25,
            ..Default::default()
        };
        plan.add(Resize, resize);
        plan.add(Compress, Options::default());
        plan.add(Convert, Options::default());
        let resized = pixels::process(&src, Resize, resize).unwrap();
        let attempt = pixels::process(&resized, Compress, Options::default()).unwrap();
        assert!(attempt.len() > resized.len() && attempt.len() < src.len());
        let expected = pixels::process(&resized, Convert, Options::default()).unwrap();
        let report = Job {
            plan,
            destination: Destination::Flow {
                dir: d.path().into(),
                keep,
                replace: false,
            },
        }
        .run(&Progress::default(), &[]);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.files.len(), if keep { 3 } else { 1 });
        assert_eq!(report.intermediate_compressions.len(), usize::from(!keep));
        if keep {
            let f = &report.files[1];
            assert_eq!(fs::read(&f.path).unwrap(), resized);
            assert_ne!(f.path, report.files[0].path);
            assert_eq!(f.before, f.after);
            assert!(f.unchanged);
        }
        assert_eq!(
            fs::read(&report.files.last().unwrap().path).unwrap(),
            expected
        );
        assert_eq!(fs::read(&path).unwrap(), src);
    }
}

fn check_quick_retry_after_output_change(replaced: bool) {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["first.jpg", "second.jpg"].map(|n| dir.path().join(n));
    let originals = [jpeg(25), jpeg(100)];
    for (path, data) in paths.iter().zip(&originals) {
        fs::write(path, data).unwrap();
    }
    let job = single_job(&paths, Compress, Delivery::Beside);
    // Same second-input lock as retry_into_alternate_directory_only_writes_failed_files.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&paths[1])
        .unwrap();
    lock.lock().unwrap();
    let first = job.run(&Progress::default(), &[]);
    drop(lock);
    assert_eq!((first.files.len(), first.errors.len()), (1, 1));
    let saved = &first.files[0];
    assert_eq!(saved.replace, Some(job.plan.files[0].key));
    assert_ne!(saved.path, paths[0]);
    let moved = dir.path().join("moved.jpg");
    fs::rename(&saved.path, &moved).unwrap();
    let retained = fs::read(&moved).unwrap();
    assert_eq!(retained, originals[0]);
    let mut foreign = retained.clone();
    if replaced {
        assert_eq!(&foreign[6..11], b"JFIF\0");
        foreign[13] ^= 1;
        assert_eq!(inspect(&foreign).unwrap(), inspect(&retained).unwrap());
        fs::write(&saved.path, &foreign).unwrap();
    }

    let report = job.run(&Progress::default(), &first.files);
    assert!(!report.cancelled);
    assert_eq!(fs::read(&moved).unwrap(), retained);
    if replaced {
        assert_eq!(fs::read(&saved.path).unwrap(), foreign);
    }
    for (path, original) in paths.iter().zip(&originals) {
        assert_eq!(&fs::read(path).unwrap(), original);
    }
    for f in &report.files {
        assert!(
            f.stamp.checked(&f.path).is_ok(),
            "stale result {:?}",
            f.path
        );
        assert_ne!(f.path, moved);
        assert!(!paths.contains(&f.path));
        if replaced {
            assert_ne!(f.path, saved.path);
        }
    }
    let second_key = job.plan.files[1].key;
    let second = report
        .files
        .iter()
        .filter(|f| f.replace == Some(second_key));
    assert_eq!(second.count(), 1, "the unaffected input must still finish");
    let recovered = report.files.iter().find(|f| f.key == saved.key);
    if let Some(f) = recovered {
        assert!(report.errors.is_empty());
        assert_eq!(report.files.len(), 2);
        assert_ne!(report.files[0].path, report.files[1].path);
        assert_eq!(fs::read(&f.path).unwrap(), retained);
    } else {
        assert_eq!((report.files.len(), report.errors.len()), (1, 1));
        assert!(report.errors[0].1.contains("first"));
    }
}

#[test]
fn retry_guard_quick_moved_copy() {
    check_quick_retry_after_output_change(false);
}

#[test]
fn retry_guard_quick_equal_size_replacement() {
    check_quick_retry_after_output_change(true);
}

#[test]
fn retry_guard_quick_in_place_never_reencodes_a_published_input() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["first.jpg", "second.jpg"].map(|n| dir.path().join(n));
    let source = jpeg(100);
    for path in &paths {
        fs::write(path, &source).unwrap();
    }
    let job = single_job(&paths, Compress, Delivery::InPlace);
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(&paths[1])
        .unwrap();
    lock.lock().unwrap();
    let first = job.run(&Progress::default(), &[]);
    drop(lock);
    assert_eq!((first.files.len(), first.errors.len()), (1, 1));
    let saved = &first.files[0];
    assert_eq!(saved.path, paths[0]);
    let bytes = saved.stamp.checked(&paths[0]).unwrap();
    assert!(bytes.len() < source.len());
    let second = job.run(&Progress::default(), &first.files);
    assert_eq!((second.files.len(), second.errors.len()), (2, 0));
    assert_eq!(saved.stamp.checked(&paths[0]).unwrap(), bytes);

    let foreign = jpeg(95);
    fs::write(&paths[0], &foreign).unwrap();
    let retry = job.run(&Progress::default(), &second.files);
    assert_eq!((retry.files.len(), retry.errors.len()), (1, 1));
    assert_eq!(retry.files[0].path, paths[1]);
    assert_eq!(retry.errors[0].2, CHANGED);
    assert_eq!(fs::read(&paths[0]).unwrap(), foreign);
}
