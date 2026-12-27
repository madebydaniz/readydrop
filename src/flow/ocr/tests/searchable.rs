use super::*;
use std::sync::atomic::Ordering::Relaxed;

fn searchable(dir: &Path, names: &[&str]) -> Job {
    fs::create_dir_all(dir.join("searchable")).unwrap();
    let mut plan = plan(dir, names);
    plan.add(Searchable, Options::default());
    Job {
        plan,
        destination: Destination::Quick(Delivery::Results(dir.join("results"))),
    }
}

#[test]
fn searchable_batch_preserves_native_blank_and_mixed_pages() {
    let dir = tempfile::tempdir().unwrap();
    let job = searchable(
        dir.path(),
        &["native.pdf", "searchable/blank.pdf", "mixed.pdf", "en.png"],
    );
    let p = Progress::default();
    let r = job.run(&p, &[]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.files.len(), 3);
    assert_eq!(
        (
            p.file.load(Relaxed),
            p.page.load(Relaxed),
            p.pages.load(Relaxed)
        ),
        (3, 4, 4)
    );
    assert_eq!((r.text.native, r.text.blank, r.text.recognized), (2, 2, 2));
    for (i, f) in r.files.iter().enumerate() {
        let source = &job.plan.files[i];
        assert_ne!(f.path, source.path);
        let original = source
            .info
            .as_ref()
            .unwrap()
            .0
            .checked(&source.path)
            .unwrap();
        let data = fs::read(&f.path).unwrap();
        if i < 2 {
            assert_eq!(data, original);
        } else {
            let (pdf, count) = pdf::read(&data).unwrap();
            assert_eq!(count, 4);
            let pages = pdf.page_iter().collect::<Vec<_>>();
            for n in [0, 2] {
                assert_eq!(
                    pdf.get_page_content(pages[n]),
                    pdf::read(&original).unwrap().0.get_page_content(pages[n])
                );
            }
            for n in [1, 3] {
                let content = pdf.get_page_content(pages[n]);
                assert!(content.windows(4).any(|s| s == b"3 Tr"));
            }
            let mut repeated = job.clone();
            repeated.plan.files = vec![scan_source(f.path.clone())];
            repeated.plan.steps[0].inputs = vec![repeated.plan.files[0].key];
            let again = repeated.run(&Progress::default(), &[]);
            assert!(again.errors.is_empty(), "{:?}", again.errors);
            assert_eq!(fs::read(&again.files[0].path).unwrap(), data);
        }
    }
}

#[test]
fn searchable_failure_discards_whole_file_retry_keeps_success() {
    let dir = tempfile::tempdir().unwrap();
    let job = searchable(dir.path(), &["scan.pdf", "mixed.pdf"]);
    let first = job.resume(
        &Progress::default(),
        &[],
        Cache {
            fail_once: Some(1),
            ..Default::default()
        },
    );
    assert_eq!(first.files.len(), 1);
    assert_eq!(first.errors[0].2, FAILED);
    assert_eq!(first.text.cache.attempts, [0, 0, 1]);
    let results = dir.path().join("results");
    assert_eq!(fs::read_dir(&results).unwrap().count(), 1);
    let next = job.resume(&Progress::default(), &first.files, first.text.cache);
    assert!(next.errors.is_empty(), "{:?}", next.errors);
    assert_eq!(next.files.len(), 2);
    assert_eq!(next.files[0].path, first.files[0].path);
    assert_eq!(next.text.cache.attempts, [0, 0, 1, 1, 2, 3]);
    assert_eq!(fs::read_dir(results).unwrap().count(), 2);
    let graphic = searchable(dir.path(), &["searchable/graphic.pdf"]);
    let r = graphic.run(&Progress::default(), &[]);
    assert!(r.files.is_empty() && r.errors[0].2 == "ocr-empty");
}

#[test]
fn searchable_five_page_recipe_preserves_dependencies() {
    let d = tempfile::tempdir().unwrap();
    let mut job = searchable(d.path(), &["en.png", "de.png", "searchable/three.pdf"]);
    let plan = &mut job.plan;
    plan.steps.clear();
    let mut o = Options::default();
    o.ocr.languages = [true, true, false].into();
    for tool in [Images, Searchable, Merge] {
        plan.add(tool, o);
    }
    let images = plan.steps[0].inputs.clone();
    let pdf = plan.files[2].key;
    plan.steps[2].inputs.push(pdf);
    assert_eq!(plan.steps[0].inputs, images);
    let key = plan.preview()[2].as_ref().unwrap()[0].key;
    let recipe = serde_json::to_string(&plan.recipe()).unwrap();
    plan.load(&serde_json::from_str(&recipe).unwrap());
    assert_eq!(plan.steps[1].inputs[0].producer(), Some(plan.steps[0].id));
    assert_eq!(plan.steps[2].inputs[0].producer(), Some(plan.steps[1].id));
    assert_eq!(plan.steps[2].inputs[1], pdf);
    assert_eq!(plan.preview()[2].as_ref().unwrap()[0].key, key);
    job.destination = Destination::Flow {
        dir: d.path().into(),
        keep: false,
        replace: false,
    };
    let report = job.run(&Progress::default(), &[]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.files.len(), 1);
    let bytes = fs::read(&report.files[0].path).unwrap();
    let (book, count) = pdf::read(&bytes).unwrap();
    assert_eq!(count, 5);
    for (i, word) in [
        "ReadyDrop",
        "Bücher",
        "Existing page 1",
        "Existing page 2",
        "Existing page 3",
    ]
    .into_iter()
    .enumerate()
    {
        let text = book.extract_text(&[i as u32 + 1]).unwrap();
        assert!(text.contains(word), "{i} {text:?}");
    }
}

#[test]
fn searchable_rotated_crops_and_multilingual_scans_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["searchable/rotated.pdf", "searchable/languages.pdf"] {
        let mut job = searchable(dir.path(), &[name]);
        if name.ends_with("languages.pdf") {
            job.plan.steps[0].options.ocr.languages = [true; 3].into();
        }
        let first = job.run(&Progress::default(), &[]);
        assert!(first.errors.is_empty(), "{:?}", first.errors);
        let f = &first.files[0];
        assert_ne!(
            f.stamp.hash,
            job.plan.files[0].info.as_ref().unwrap().0.hash
        );
        job.plan.files[0] = scan_source(f.path.clone());
        job.plan.steps[0].inputs[0] = job.plan.files[0].key;
        let second = job.run(&Progress::default(), &[]);
        assert!(second.errors.is_empty(), "{:?}", second.errors);
        assert_eq!(second.files[0].stamp.hash, f.stamp.hash);
    }
}

#[test]
fn searchable_retry_reuses_indexed_parent_after_later_step_fails() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = searchable(dir.path(), &["en.png", "searchable/three.pdf"]);
    let plan = &mut job.plan;
    plan.steps.clear();
    for tool in [Images, Searchable, Merge] {
        plan.add(tool, Options::default());
    }
    plan.steps[2].inputs.push(plan.files[1].key);
    job.destination = Destination::Flow {
        dir: dir.path().to_owned(),
        keep: true,
        replace: false,
    };
    fs::write(&plan.files[1].path, "changed").unwrap();
    let first = job.run(&Progress::default(), &[]);
    assert_eq!(first.files.len(), 2);
    assert!(!first.errors.is_empty());
    let retry = job.resume(&Progress::default(), &first.files, first.text.cache);
    assert_eq!(retry.files.len(), 2);
    assert_eq!(first.files[1].path, retry.files[1].path);
    assert_eq!(retry.text.cache.attempts, [0]);
    assert_eq!(retry.text.recognized, 0);
}

#[test]
fn searchable_repairs_invalid_native_words_once_without_duplicating_valid_text() {
    for name in ["broken-native", "partial-map"] {
        let d = tempfile::tempdir().unwrap();
        let mut job = searchable(d.path(), &[&format!("searchable/{name}.pdf")]);
        let original = fs::read(&job.plan.files[0].path).unwrap();
        let mut last = vec![];
        for pass in 1..=2 {
            let r = job.run(&Progress::default(), &[]);
            assert!(r.errors.is_empty(), "{name} {pass} {:?}", r.errors);
            let f = &r.files[0];
            let data = fs::read(&f.path).unwrap();
            let text = pdf::read(&data).unwrap().0.extract_text(&[1]).unwrap();
            assert_eq!(text.matches("HEADER").count(), 1, "{text:?}");
            assert_eq!(text.matches("ReadyDrop").count(), 1, "{name} {text:?}");
            assert!(data != original);
            if pass == 2 {
                assert!(last == data);
            }
            last = data;
            job.plan.files[0] = scan_source(f.path.clone());
            job.plan.steps[0].inputs[0] = job.plan.files[0].key;
        }
    }
}

#[test]
fn searchable_does_not_publish_when_damaged_word_is_obscured() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = searchable(dir.path(), &["searchable/broken-native.pdf"]);
    let path = job.plan.files[0].path.clone();
    let (mut doc, _) = pdf::read(&fs::read(&path).unwrap()).unwrap();
    let page = doc.page_iter().next().unwrap();
    doc.add_page_contents(page, b"1 g 0 0 200 65 re f".to_vec())
        .unwrap();
    doc.save(&path).unwrap();
    job.plan.files[0] = scan_source(path);
    job.plan.steps[0].inputs[0] = job.plan.files[0].key;
    let r = job.run(&Progress::default(), &[]);
    assert!(r.files.is_empty());
    assert_eq!(r.errors[0].2, "ocr-layout");
}

#[test]
fn seed_model_recognizes_image_and_creates_searchable_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let manager = models::Manager::open(dir.path());
    assert!(manager.engine() && !manager.error);
    eprintln!(
        "OCR executable: {}",
        dunce::canonicalize(runtime().unwrap())
            .unwrap()
            .join(binary())
            .display()
    );
    let run = |job: Job| {
        let snapshot = manager
            .acquire([job.plan.steps[0].options.ocr.languages])
            .unwrap();
        let report = job.execute(&Progress::default(), &[], Cache::default(), Some(snapshot));
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        report
    };
    let text = run(quick(dir.path(), &["en.png"])).text.preview.unwrap();
    assert!(text.contains("ReadyDrop reads") && text.contains("4827"));
    let job = searchable(dir.path(), &["scan.pdf"]);
    let source = fs::read(dir.path().join("scan.pdf")).unwrap();
    let before = pdf::read(&source).unwrap().0;
    assert!(
        !before
            .extract_text(&[1])
            .unwrap_or_default()
            .contains("ReadyDrop")
    );
    let report = run(job);
    let result = fs::read(&report.files[0].path).unwrap();
    let book = pdf::read(&result).unwrap().0;
    let layer = book.extract_text(&[1]).unwrap();
    assert!(layer.contains("ReadyDrop"), "{layer:?}");
    assert_eq!(source, fs::read(dir.path().join("scan.pdf")).unwrap());
    eprintln!("Offline image: {text:?}, searchable PDF: {layer:?}");
}
