use super::*;
use job::{Delivery, Destination, Job, Progress};
use std::fs;

fn scan_source(path: PathBuf) -> Original {
    Original::scan(crate::shelf::Source {
        content: Default::default(),
        path,
        directory: false,
        reference: Default::default(),
    })
}
fn plan(dir: &Path, names: &[&str]) -> Plan {
    let fixtures = if crate::platform::resources::installed_test() {
        std::env::current_exe().unwrap().with_file_name("fixtures")
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr")
    };
    let files = names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            fs::copy(fixtures.join(name), &path).unwrap();
            scan_source(path)
        })
        .collect();
    Plan {
        files,
        steps: vec![],
    }
}
fn quick(dir: &Path, names: &[&str]) -> Job {
    let mut plan = plan(dir, names);
    plan.add(Extract, Options::default());
    Job {
        plan,
        destination: Destination::Quick(Delivery::Results(dir.into())),
    }
}
#[cfg(unix)]
#[test]
fn worker_resolves_runtime_and_model_directories_before_launch() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let plan = plan(base, &["en.png"]);
    let root = base.join("Ready Drop ü");
    let models = base.join("User OCR");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&models).unwrap();
    fs::write(root.join(binary()), []).unwrap();
    fs::write(models.join("eng.traineddata"), []).unwrap();
    std::os::unix::fs::symlink(&root, base.join("runtime-link")).unwrap();
    std::os::unix::fs::symlink(&models, base.join("models-link")).unwrap();
    let doc = Document::at(
        base.join("runtime-link"),
        base.join("models-link"),
        &fs::read(base.join("en.png")).unwrap(),
        plan.files[0].info.as_ref().unwrap().1,
        Settings::default(),
    )
    .unwrap();
    assert_eq!(doc.root, root.canonicalize().unwrap());
    assert_eq!(doc.models, models.canonicalize().unwrap());
}

fn run(job: &Job) -> job::Report {
    let report = job.run(&Progress::default(), &[]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let text = report.text.preview.as_ref().unwrap();
    let result = report.files.last().unwrap();
    assert_eq!(fs::read(&result.path).unwrap(), text.as_bytes());
    assert_eq!(result.path.extension().unwrap(), "txt");
    assert!(result.replace.is_none());
    report
}

#[test]
fn ocr_reference_languages_orientation_alpha_and_collision() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let taken = dir.join("Extracted Text.txt");
    fs::write(&taken, "Keep me").unwrap();
    for (name, languages, reference) in [
        (
            "en.png",
            [true, false, false],
            include_str!("../../../tests/ocr/en.txt"),
        ),
        (
            "de.png",
            [false, true, false],
            include_str!("../../../tests/ocr/de.txt"),
        ),
        (
            "fa.png",
            [true, false, true],
            include_str!("../../../tests/ocr/fa.txt"),
        ),
        (
            "persian.png",
            [false, false, true],
            include_str!("../../../tests/ocr/persian.txt"),
        ),
        (
            "mixed-fa.png",
            [true, false, true],
            include_str!("../../../tests/ocr/mixed-fa.txt"),
        ),
        (
            "rotated.jpg",
            [true, false, false],
            include_str!("../../../tests/ocr/en.txt"),
        ),
        (
            "alpha.webp",
            [true, false, false],
            include_str!("../../../tests/ocr/en.txt"),
        ),
    ] {
        let mut job = quick(dir, &[name]);
        job.plan.steps[0].options.ocr.languages = languages.into();
        let original = fs::read(dir.join(name)).unwrap();
        let report = run(&job);
        assert_eq!(report.text.recognized, 1);
        let text = report.text.preview.unwrap();
        let body = text.split_once("--- Page 1 ---\n").unwrap().1;
        println!("OCR {name} {body:?}");
        if name == "mixed-fa.png" {
            assert!(
                body.contains("این یک متن آزمایشی است.")
                    && body.contains("کتاب‌های فارسی را می‌خوانم.")
                    && body.contains("۴۵۶")
                    && body.contains("ReadyDrop")
                    && body.contains("2026")
            );
        } else if name == "fa.png" {
            assert!(
                body.contains("کتاب‌های فارسی")
                    && body.contains("ReadyDrop")
                    && body.contains("آزمایش متن")
            );
            assert!(body.contains("ReadyDrop 2026") && body.contains("سلام دنیا"));
        } else {
            assert_eq!(body, reference.replace("\r\n", "\n"));
        }
        assert_ne!(report.files[0].path, taken);
        assert_eq!(fs::read(dir.join(name)).unwrap(), original);
    }
    assert_eq!(fs::read_to_string(taken).unwrap(), "Keep me");
}

#[test]
fn ocr_scale_choice_requires_evidence_beyond_line_count() {
    let candidate = |text: &str, confidence, coverage| PageText {
        status: Status::Ocr,
        text: text.into(),
        placement: None,
        graphics: false,
        skipped: false,
        quality: Some(Quality {
            confidence,
            coverage,
        }),
    };
    let missed = candidate("one", 93, 45);
    let complete = candidate("one\ntwo", 88, 98);
    assert!(missed.needs_retry() && complete.improves(&missed));
    assert!(!candidate("one\ntwo\nthree", 48, 100).improves(&missed));
    assert!(!candidate("one\ntwo\nthree", 88, 98).improves(&complete));
    assert!(candidate("one\ntwo", 91, 98).improves(&complete));
    assert!(!candidate("one", 95, 98).needs_retry());
}

#[test]
fn ocr_printed_mixed_runs_and_multilingual_controls() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("quality/dev")).unwrap();
    for (name, languages, reference) in [
        (
            "quality/dev/order.png",
            [true, false, true],
            include_str!("../../../tests/ocr/quality/dev/order.txt"),
        ),
        (
            "quality/dev/english.png",
            [true, false, true],
            include_str!("../../../tests/ocr/quality/dev/english.txt"),
        ),
        (
            "en.png",
            [true; 3],
            include_str!("../../../tests/ocr/en.txt"),
        ),
        (
            "de.png",
            [true; 3],
            include_str!("../../../tests/ocr/de.txt"),
        ),
    ] {
        let mut job = quick(dir.path(), &[name]);
        job.plan.steps[0].options.ocr.languages = languages.into();
        let text = run(&job).text.preview.unwrap();
        let body = text.split_once("--- Page 1 ---\n").unwrap().1;
        assert_eq!(
            body.replace(['\u{200e}', '\u{200f}'], ""),
            reference.replace("\r\n", "\n"),
            "{name}"
        );
    }
}

#[test]
fn ocr_pdf_routes_force_and_reordered_shelf() {
    let d = tempfile::tempdir().unwrap();
    let mut job = quick(d.path(), &["en.png", "mixed.pdf", "en.txt"]);
    let step = &mut job.plan.steps[0];
    assert_eq!(step.inputs.len(), 2);
    step.inputs.reverse();
    let report = run(&job);
    let text = report.text.preview.unwrap();
    println!("OCR mixed-and-image {text:?}");
    assert!(text.starts_with("=== File 1: mixed.pdf"));
    assert!(text.contains("=== File 2: en.png"));
    assert_eq!(text.matches("Reference header").count(), 1);
    assert_eq!(text.matches("ReadyDrop reads").count(), 3);
    assert_eq!(text.matches("native PDF").count(), 1);
    assert_eq!(
        (
            report.text.blank,
            report.text.native,
            report.text.recognized
        ),
        (1, 1, 3)
    );
    let scan = run(&quick(d.path(), &["scan.pdf"]));
    assert_eq!((scan.text.native, scan.text.recognized), (0, 1));
    assert!(scan.text.preview.unwrap().contains("ReadyDrop reads"));
    let mut force = quick(d.path(), &["native.pdf"]);
    force.plan.steps[0].options.ocr.force = true;
    let r = run(&force);
    assert_eq!((r.text.native, r.text.recognized), (0, 1));
    assert!(r.text.preview.unwrap().contains("native PDF"));
}

#[test]
fn ocr_flow_independent_inputs_typed_artifacts_and_old_ids() {
    let d = tempfile::tempdir().unwrap();
    for tool in [Resize, Images] {
        let mut plan = plan(d.path(), &["en.png", "native.pdf"]);
        plan.add(
            tool,
            Options {
                limit: 700,
                ..Default::default()
            },
        );
        let first = plan.steps[0].inputs.clone();
        plan.add(Extract, Options::default());
        let child = plan.steps[1].inputs[0];
        assert_eq!(child.producer(), Some(plan.steps[0].id));
        plan.steps[1].inputs.push(plan.files[1].key);
        assert_eq!(plan.steps[0].inputs, first);
        let out = plan.preview()[1].as_ref().unwrap()[0].clone();
        assert_eq!(out.kind, Kind::Text);
        for (i, t) in [
            Resize, Convert, Compress, Strip, Images, Merge, Combine, Optimize, Extract, Searchable,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(t as usize, i);
            assert!(!t.accepts(out.kind));
        }
        let recipe = plan.recipe();
        plan.load(&recipe);
        assert!(matches!(plan.steps[1].inputs[1], Input::Slot(None, _)));
        plan.steps[1].inputs[1] = plan.files[1].key;
        assert_eq!(plan.preview()[1].as_ref().unwrap()[0].key, out.key);
        let job = Job {
            plan,
            destination: Destination::Flow {
                dir: d.path().into(),
                keep: false,
                replace: false,
            },
        };
        let r = run(&job);
        assert_eq!(r.files.len(), 1);
        let text = r.text.preview.unwrap();
        println!("{tool:?} {text}");
        assert!(text.contains("ReadyDrop") && text.contains("native PDF"));
    }
}

#[test]
fn ocr_partial_retry_caches_only_successes_and_rechecks_sources() {
    let d = tempfile::tempdir().unwrap();
    let mut job = quick(d.path(), &["mixed.pdf"]);
    let mut cache = Cache {
        fail_once: Some(1),
        ..Default::default()
    };
    let p = Progress::default();
    let first = job.resume(&p, &[], cache);
    assert!(first.files.is_empty() && first.errors.iter().any(|e| e.2 == FAILED));
    let partial = first.text.preview.unwrap();
    assert!(partial.contains("Reference header") && partial.contains("[Page failed]"));
    cache = first.text.cache;
    assert_eq!(cache.attempts, [0, 1, 2, 3]);
    let second = job.resume(&p, &[], cache);
    assert!(second.errors.is_empty());
    assert_eq!(second.files.len(), 1);
    let text = second.text.preview.unwrap();
    assert_eq!(text.matches("Reference header").count(), 1);
    assert_eq!(text.matches("ReadyDrop reads").count(), 2);
    assert_eq!(second.text.cache.attempts, [0, 1, 2, 3, 1]);
    job.plan.steps[0].options.ocr.force = true;
    let third = job.resume(&p, &[], second.text.cache);
    assert_eq!(third.text.cache.attempts.len(), 9);
    fs::write(d.path().join("mixed.pdf"), b"%PDF-1.6 broken").unwrap();
    let changed = job.resume(&p, &[], third.text.cache);
    assert!(changed.text.preview.is_none() && changed.errors.iter().any(|e| e.2 == CHANGED));
}

#[test]
fn ocr_read_only_forms_locked_bad_files_and_missing_assets() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut job = quick(root, &["form.pdf", "locked.pdf"]);
    assert_eq!(job.plan.files[1].info, Err("flow-locked"));
    fs::write(root.join("bad.pdf"), b"%PDF-1.6 broken").unwrap();
    assert_eq!(scan_source(root.join("bad.pdf")).info, Err(INVALID));
    let kind = job.plan.files[0].info.as_ref().unwrap().1;
    assert!(matches!(kind, Kind::ReadPdf(1)));
    assert!(Extract.accepts(kind));
    for tool in [Merge, Optimize, Combine, Searchable] {
        assert!(!tool.accepts(kind));
    }
    let bytes = fs::read(root.join("form.pdf")).unwrap();
    assert_eq!(pdf::optimize(&bytes), Err("flow-form"));
    job.plan.files.truncate(1);
    assert_eq!(run(&job).text.native, 1);
    assert_eq!(pdf::scan(b"%PDF-1.6 broken"), Err(INVALID));
    assert!(matches!(
        Document::at(root.into(), root.into(), &bytes, kind, Settings::default()),
        Err(RUNTIME)
    ));
    fs::write(root.join(binary()), b"").unwrap();
    assert!(matches!(
        Document::at(root.into(), root.into(), &bytes, kind, Settings::default()),
        Err("ocr-language-missing")
    ));
}

#[test]
fn ocr_blank_and_no_text_are_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = quick(dir.path(), &["en.png"]);
    let path = dir.path().join("page.png");
    let mut picture = image::GrayImage::from_pixel(320, 180, image::Luma([255]));
    for status in ["ocr-blank", "ocr-empty"] {
        picture.save(&path).unwrap();
        let file = scan_source(path.clone());
        job.plan.steps[0].inputs = vec![file.key];
        job.plan.files = vec![file];
        let r = job.run(&Progress::default(), &[]);
        assert_eq!(r.errors[0].2, status);
        assert!(r.files.is_empty() && r.text.preview.is_none());
        picture.put_pixel(25, 25, image::Luma([0]));
    }
}

#[test]
fn ocr_cancel_active_process_and_leave_no_output() {
    for tool in [Extract, Searchable, Word] {
        cancel_active(tool);
    }
}

mod searchable;
fn cancel_active(tool: Tool) {
    let d = tempfile::tempdir().unwrap();
    let mut job = quick(d.path(), &["mixed.pdf"]);
    job.plan.steps[0].tool = tool;
    let p = Progress::default();
    let report = std::thread::scope(|s| {
        s.spawn(|| {
            let now = Instant::now();
            while p.page.load(std::sync::atomic::Ordering::Relaxed) == 0
                && now.elapsed() < Duration::from_secs(30)
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(40));
            p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        job.run(&p, &[])
    });
    assert!(report.cancelled && report.files.is_empty());
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
}
#[gpui::test]
fn clipboard_image_resizes_then_extracts_without_touching_the_source(
    cx: &mut gpui::TestAppContext,
) {
    use crate::content::{Offer, Store};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let paths = store
        .import(vec![
            Offer {
                image: Some(include_bytes!("../../../tests/ocr/en.png").to_vec()),
                ..Default::default()
            },
            Offer {
                text: Some("https://example.org/foo.png".into()),
                ..Default::default()
            },
            Offer {
                text: Some("%PDF-1.6 is a string".into()),
                ..Default::default()
            },
        ])
        .unwrap();
    let before = fs::read(&paths[0]).unwrap();
    cx.update(|c| c.set_global(store));
    let (view, w) = cx.add_window_view(crate::ShelfWindow::new);
    let files = view.update(w, |v, _| {
        v.shelf.add(&paths);
        v.shelf.apply_scan(v.shelf.scan()());
        v.shelf.batch().into_iter().map(Original::scan).collect()
    });
    let mut plan = Plan {
        files,
        steps: vec![],
    };
    for tool in [Convert, Images, Extract, Resize] {
        plan.steps.clear();
        plan.add(
            tool,
            Options {
                limit: 700,
                ..Default::default()
            },
        );
        assert_eq!(plan.steps[0].inputs, [plan.files[0].key]);
    }
    plan.add(Extract, Options::default());
    assert_eq!(plan.steps[1].inputs[0].producer(), Some(plan.steps[0].id));
    let result = run(&Job {
        plan,
        destination: Destination::Flow {
            dir: dir.path().into(),
            keep: false,
            replace: false,
        },
    });
    assert!(result.text.preview.unwrap().contains("ReadyDrop"));
    assert_eq!(fs::read(&paths[0]).unwrap(), before);
}
#[test]
#[ignore = "Live model download, then offline OCR through a profile lease"]
fn french_profile_download_and_offline_worker() {
    use models::*;
    let d = tempfile::tempdir().unwrap();
    let m = Manager::open(d.path());
    let fr = CATALOG.iter().find(|m| m.id == "fra").unwrap();
    let first = m.begin(fr).unwrap();
    m.cancel("fra");
    first.run();
    assert_eq!(m.status("fra"), Status::Missing);
    m.begin(fr).unwrap().run();
    assert_eq!(m.status("fra"), Status::Installed);
    if crate::platform::resources::installed_test() {
        let target = std::env::current_dir().unwrap().join("downloaded-profile");
        assert!(!target.exists());
        fs::rename(d.path(), target).unwrap();
        return;
    }
    offline_french(d.path());
}

#[test]
#[ignore = "Second process of the isolated package language check"]
fn package_french_offline_after_restart() {
    assert!(crate::platform::resources::installed_test());
    let dir = std::env::current_dir().unwrap().join("downloaded-profile");
    assert!(dir.is_dir());
    offline_french(&dir);
}

fn offline_french(dir: &Path) {
    use models::*;
    let fr = CATALOG.iter().find(|m| m.id == "fra").unwrap();
    let next = Manager::open(dir);
    let mut job = quick(dir, &["fr.png"]);
    let languages = Languages::preferred("fr");
    job.plan.steps[0].options.ocr.languages = languages;
    let snapshot = next.acquire([languages]).unwrap();
    next.remove(fr).unwrap();
    assert_eq!(next.status("fra"), Status::Pending);
    let result = job.execute(&Progress::default(), &[], Cache::default(), Some(snapshot));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let text = result.text.preview.unwrap();
    eprintln!("fra via pinned model in isolated profile: {text}");
    assert!(text.contains("Bonjour Québec") && text.contains("4827"));
    assert_eq!(next.status("fra"), Status::Missing);
    assert_eq!(Manager::open(dir).status("fra"), Status::Missing);
}
#[test]
fn tsv_word_padding_preserves_layout_without_accepting_different_text() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let status = std::process::Command::new(runtime().unwrap().join(binary()))
        .args(["-e", concat!(include_str!("layout.cjs"), "\n", r#"
const assert = require('node:assert/strict');
const api = {GetTSVText: () => '4\n5\t1\t1\t1\t1\t1\t10\t12\t40\t15\t95\tPanel\n5\t1\t1\t1\t1\t2\t60\t12\t75\t15\t90\t padding  \n'};
const [row] = layout(api, 'Panel padding');
assert.deepEqual(row.words.map(w => [w.word, w.x, w.w]), [['Panel',10,40], ['padding',60,75]]);
for (const mismatch of ['Panel pad ding', 'Panel padded', 'padding Panel']) {
  assert.equal(layout(api, mismatch)[0].words.length, 0);
}
"#)])
        .status().unwrap();
    assert!(status.success());
}

#[test]
fn page_workers_fit_a_windows_command_line() {
    // Budget three MAX_PATHs (node, read permission and models), flags,
    // language codes and page arguments in addition to the quoted script.
    for mode in ["docx", "redact-page", "markdown", "layer"] {
        let source = page_script(mode);
        let units = source.encode_utf16().count() + source.matches('"').count();
        assert!(units + 3 * 260 + 512 < 32_767, "{mode}: {units}");
    }
}

#[test]
fn editable_ocr_requires_matching_geometry_and_protects_identifiers() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let status = std::process::Command::new(runtime().unwrap().join(binary()))
        .args([
            "-e",
            concat!(
                include_str!("layout.cjs"),
                "\n",
                include_str!("word.cjs"),
                "\n",
                r#"
const assert = require('node:assert/strict');
const box = (word, x, confidence=96) => ({word, x, y:5, w:9, h:12, confidence});
const row = (...words) => ({words,line:words.map(b=>b.word).join(' ')});
const a = row(box('Buro',1,88),box('für',13),box('123',30));
const b = row(box('Büro',1),box('für',13),box('123',30));
assert.equal(matchedLine(a,b,accentedWord), b);
for (const diff of [{x:2},{confidence:88},{word:'Bären'}]) {
  const alt=structuredClone(b);
  Object.assign(alt.words[0],diff);
  assert.equal(matchedLine(a,alt,accentedWord), a);
}
b.words[2].word='133';
assert.equal(matchedLine(a,b,accentedWord), a);
for (const v of ['ABC','xy-۴','xy2','۱۲۳','abc.com']) {
  assert.equal(suspect(row(box(v,1,25),box('سند',15),box('کاری',28))),undefined);
}
assert.equal(suspect(row(box('app',1),box('سند',15),box('کاری',28))),undefined);
const lead = row(box('۴۵۶',32),box('شماره',18),box('نامه',1));
const misplaced = row(box('۹۹',1),box('بند',34),box('قرارداد',18));
assert.equal(wordReadingOrder(lead),'۴۵۶ شماره نامه');
misplaced.line = '۹۹ \u200fبند قرارداد\u200e';
assert.equal(wordReadingOrder(misplaced),'بند قرارداد ۹۹');
assert.equal(misplaced.words.at(-1).word, '۹۹');
for (const skip of [
  row(box('۲',1),box('جدول',32),box('۷',16)),
  row(box('۲',1),box('جدول',32),box('سال',7)),
  row(box('۷',1),box('صورت',32),box('Inv',16)),
  row(box('۲',1),box('صورت',32),{...box('بند',16),y:45}),
]) assert.equal(wordReadingOrder(skip),skip.line);

"#
            ),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}
