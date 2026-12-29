use super::{
    plan::{Plan, prepare},
    writer::{Job, Staging},
    *,
};
use crate::Shelf;
use std::{
    collections::HashSet,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};
use tempfile::tempdir;

fn collect(paths: &[PathBuf]) -> Vec<crate::shelf::Source> {
    let mut shelf = Shelf::default();
    shelf.add(paths);
    shelf.apply_scan(shelf.scan()());
    assert_eq!(shelf.items.len(), paths.len());
    shelf.items.iter().map(|i| i.source()).collect()
}
fn job(plan: Plan, output: &Path, options: Options, secret: Option<Secret>) -> Job {
    Job {
        plan: Arc::new(plan),
        output: output.to_owned(),
        options,
        secret,
        progress: Progress::default(),
    }
}
fn scan(paths: &[PathBuf], output: &Path) -> Plan {
    prepare(
        &mut collect(paths),
        &Exclusions::default(),
        &mut HashSet::new(),
        output,
        &Progress::default(),
    )
    .unwrap()
}

#[test]
fn before_preview_and_after_preview_replacements_are_never_archived() {
    let dir = tempdir().unwrap();
    let a = dir.path().join("A.txt");
    let b = dir.path().join("B.txt");
    let out = dir.path().join("out.zip");
    fs::write(&a, "original").unwrap();
    let mut inputs = collect(std::slice::from_ref(&a));
    let before = scan(std::slice::from_ref(&a), &out);
    fs::rename(&a, &b).unwrap();
    fs::write(&a, "replacement").unwrap();
    assert!(
        job(before, &out, Options::default(), None)
            .run(Staging::new(&out).unwrap())
            .is_err()
    );
    assert!(!out.exists());
    let result = prepare(
        &mut inputs,
        &Exclusions::default(),
        &mut HashSet::new(),
        &out,
        &Progress::default(),
    );
    #[cfg(target_os = "macos")]
    {
        job(result.unwrap(), &out, Options::default(), None)
            .run(Staging::new(&out).unwrap())
            .unwrap();
        let mut reader = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
        let mut contents = String::new();
        reader
            .by_name("B.txt")
            .unwrap()
            .read_to_string(&mut contents)
            .unwrap();
        assert_eq!(contents, "original");
    }
    #[cfg(not(target_os = "macos"))]
    assert!(result.is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn include_once_tracks_the_preview_root_when_another_source_reuses_its_path() {
    let dir = tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let atlas = base.join("Atlas");
    let moved = base.join("Atlas Moved");
    let logs = base.join("Logs");
    for (root, content) in [(&atlas, "original Atlas"), (&logs, "original Logs")] {
        fs::create_dir(root).unwrap();
        fs::write(root.join("session.log"), content).unwrap();
        fs::write(root.join("keep.txt"), "keep").unwrap();
    }
    let mut shelf = Shelf::default();
    shelf.add(&[atlas.clone(), logs.clone()]);
    shelf.apply_scan(shelf.scan()());
    let mut sources = shelf.batch();
    let mut options = Options::default();
    options.exclusions.rules.push(Rule {
        pattern: "*.log".into(),
        enabled: true,
    });
    let mut include = HashSet::new();
    let mut out = dir.path().join("first.zip");
    let preview = |sources: &mut [crate::shelf::Source],
                   include: &mut HashSet<PathBuf>,
                   out: &Path,
                   options: &Options| {
        prepare(
            sources,
            &options.exclusions,
            include,
            out,
            &Progress::default(),
        )
        .unwrap()
    };
    assert_eq!(
        preview(&mut sources, &mut include, &out, &options).excluded,
        2
    );
    fs::rename(&atlas, &moved).unwrap();
    fs::rename(&logs, &atlas).unwrap();
    let refreshed = preview(&mut sources, &mut include, &out, &options);
    let chosen = refreshed
        .notices
        .iter()
        .find(|n| n.name == "Atlas/session.log")
        .unwrap();
    assert_eq!(chosen.path, atlas.join("session.log"));
    include.insert(chosen.path.clone());

    let check = |plan: &Plan| {
        assert_eq!(plan.files, 3);
        assert_eq!(plan.excluded, 1);
        assert_eq!(plan.notices[0].name, "Atlas Moved/session.log");
        assert!(plan.entries.iter().any(|e| e.name == "Atlas/session.log"));
    };
    check(&preview(&mut sources, &mut include, &out, &options));
    out = dir.path().join("second.zip");
    options.compression = Compression::Fast;
    check(&preview(&mut sources, &mut include, &out, &options));
    let stage = Staging::new(&out).unwrap();
    let retry = Retry {
        options: options.clone(),
        inputs: sources
            .iter()
            .map(RetryInput::capture)
            .collect::<Result<_, _>>()
            .unwrap(),
        output: out.clone(),
        include,
        partial: stage.partial.clone(),
    };
    let saved: Retry = serde_json::from_slice(&serde_json::to_vec(&retry).unwrap()).unwrap();
    shelf.apply_scan(shelf.scan()());
    let (mut restored, mut include) = saved.restore(&shelf).unwrap();
    assert_eq!(saved.options, options);
    let unrelated = base.join("unrelated");
    fs::create_dir(&unrelated).unwrap();
    let mut replacement = Shelf::default();
    replacement.add(&[unrelated]);
    replacement.apply_scan(replacement.scan()());
    assert!(saved.restore(&replacement).is_err());
    let plan = preview(&mut restored, &mut include, &saved.output, &saved.options);
    check(&plan);
    job(plan, &out, saved.options, None).run(stage).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    assert!(zip.by_name("Atlas Moved/session.log").is_err());
    let mut content = String::new();
    zip.by_name("Atlas/session.log")
        .unwrap()
        .read_to_string(&mut content)
        .unwrap();
    assert_eq!(content, "original Logs");
}

#[test]
fn exclusion_defaults_are_editable_platform_rules() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("debug.log"), "log").unwrap();
    let mut defaults = Exclusions::default();
    let expected: &[&str] = if cfg!(target_os = "macos") {
        &[".DS_Store", "._*", "__MACOSX/"]
    } else if cfg!(windows) {
        &["Thumbs.db", "ehthumbs.db", "desktop.ini"]
    } else {
        &[".directory"]
    };
    assert_eq!(defaults.enabled().collect::<Vec<_>>(), expected);
    let sample = expected[0];
    fs::write(root.join(sample), "info").unwrap();
    let scan_rules = |rules: &Exclusions| {
        prepare(
            &mut collect(std::slice::from_ref(&root)),
            rules,
            &mut HashSet::new(),
            &dir.path().join("out.zip"),
            &Progress::default(),
        )
        .unwrap()
    };
    let plan = scan_rules(&defaults);
    assert_eq!(plan.excluded, 1);
    assert_eq!(plan.notices[0].reason, sample);
    assert!(plan.entries.iter().any(|e| e.name == "project/.git"));
    defaults.rules[0].enabled = false;
    assert_eq!(scan_rules(&defaults).excluded, 0);
    defaults.rules.clear();
    let json = serde_json::to_string(&defaults).unwrap();
    assert_eq!(json, r#"{"rules":[]}"#);
    assert_eq!(
        scan_rules(&serde_json::from_str(&json).unwrap()).excluded,
        0
    );
}

#[test]
fn legacy_exclusions_become_unique_tags_without_losing_enabled_rules() {
    let json = r#"{"exclusions":{"mac":true,"git":true,"rules":[
        {"pattern":".git","enabled":false},{"pattern":"*.log","enabled":false},
        {"pattern":"tmp/","enabled":true},{"pattern":".DS_Store","enabled":true}
    ]}}"#;
    let options: Options = serde_json::from_str(json).unwrap();
    let shelf: Overrides = serde_json::from_str(json).unwrap();
    assert_eq!(shelf.exclusions.as_ref(), Some(&options.exclusions));
    let rules = &options.exclusions.rules;
    assert_eq!(
        rules
            .iter()
            .map(|r| (r.pattern.as_str(), r.enabled))
            .collect::<Vec<_>>(),
        [
            (".DS_Store", true),
            ("._*", true),
            ("__MACOSX/", true),
            (".git", true),
            ("*.log", false),
            ("tmp/", true)
        ]
    );
    let saved = serde_json::to_value(&options).unwrap();
    assert!(saved["exclusions"].get("mac").is_none());
    assert!(saved["exclusions"].get("git").is_none());
    assert_eq!(serde_json::from_value::<Options>(saved).unwrap(), options);
    let empty: Overrides =
        serde_json::from_str(r#"{"exclusions":{"mac":false,"git":false,"rules":[]}}"#).unwrap();
    assert!(empty.apply(options).exclusions.rules.is_empty());
}

#[test]
fn tree_rules_are_relative_case_sensitive_and_prune_without_following_links() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("Project");
    for folder in [
        "nested/.git",
        "nested/__MACOSX",
        "nested/tmp",
        "build",
        "nested/build",
        "node_modules/inner",
        "empty",
    ] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    for f in [
        ".git",
        ".gitignore",
        ".gitattributes",
        ".hidden",
        "._test",
        "nested/build/keep.txt",
        "nested/a.log",
        "tmp",
        "nested/tmp/ignored",
        "nested/B.LOG",
        "nested/.DS_Store",
        "build/c",
        "node_modules/inner/ignored",
    ] {
        fs::write(root.join(f), "file").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();
    let options = Exclusions {
        rules: MAC_RULES
            .iter()
            .copied()
            .chain([".git", "*.log", "tmp/", "node_modules/", "build/**"])
            .map(Rule::new)
            .collect(),
    };
    let mut selected = collect(&[root.join("nested/B.LOG"), root.clone()]);
    let mut make = |mut include| {
        prepare(
            &mut selected,
            &options,
            &mut include,
            &root.join("out.zip"),
            &Progress::default(),
        )
        .unwrap()
    };
    let plan = make(HashSet::new());
    let names = plan
        .entries
        .iter()
        .map(|e| e.name.as_str())
        .collect::<Vec<_>>();
    for file in [
        "Project/.gitignore",
        "Project/.gitattributes",
        "Project/.hidden",
        "Project/tmp",
        "Project/nested/build/keep.txt",
        "Project/empty",
        "Project/nested/B.LOG",
    ] {
        assert_eq!(names.iter().filter(|n| **n == file).count(), 1);
    }
    for file in [
        ".git",
        "a.log",
        "node_modules",
        "c",
        "._test",
        "loop",
        ".DS_Store",
        "__MACOSX",
    ] {
        assert!(!names.iter().any(|n| n.ends_with(&format!("/{file}"))));
    }
    assert!(
        plan.notices
            .iter()
            .any(|n| n.name == "Project/nested/B.LOG" && n.reason == tr("arc-overlap"))
    );
    assert!(plan.notices.iter().any(|n| n.path.ends_with("node_modules")
        && n.name == "Project/node_modules"
        && n.optional));
    assert!(!plan.notices.iter().any(|n| n.path.ends_with("inner")));
    assert!(
        plan.notices
            .iter()
            .any(|n| n.name == "Project/nested/tmp" && n.reason == "tmp/")
    );
    assert!(!names.contains(&"Project/nested/tmp/ignored"));
    let included = make(HashSet::from([root.join("nested/a.log")]));
    assert_eq!(plan.files + 1, included.files);
    assert_eq!(plan.excluded, included.excluded + 1);
    assert!(
        included
            .entries
            .iter()
            .any(|e| e.name == "Project/nested/a.log")
    );
    for pat in ["!abc", "x\\y", "[", "/abc", "a//b"] {
        assert!(plan::validate(pat).is_err());
    }
}
#[test]
fn override_only_detaches_changed_group_and_frozen_job_does_not_change() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("defaults.json");
    let mut defaults = Defaults::load(path.clone());
    let empty = Exclusions { rules: vec![] };
    let mut shelf = Overrides::default();
    shelf.merge(&Overrides {
        exclusions: Some(empty.clone()),
        ..Default::default()
    });
    let temp = Overrides {
        compression: Some(Compression::Maximum),
        ..Default::default()
    };
    let snapshot = temp.apply(shelf.apply(defaults.options.clone()));
    defaults
        .save(Options {
            format: Format::SevenZip,
            protection: Protection::Saved,
            ..Default::default()
        })
        .unwrap();
    let loaded = Defaults::load(path).options;
    let effective = shelf.apply(loaded.clone());
    assert_eq!(effective.exclusions, empty);
    assert_eq!(effective.format, Format::SevenZip);
    assert_eq!(effective.protection, Protection::Saved);
    assert_eq!(snapshot.format, Format::Zip);
    assert_eq!(snapshot.compression, Compression::Maximum);
    assert_eq!(snapshot.protection, Protection::Off);
    assert_eq!(Overrides::default().apply(loaded.clone()), loaded);
    let mut custom = Overrides::from_options(snapshot);
    let saved = loaded.clone();
    for group in [
        Group::Format,
        Group::Compression,
        Group::Password,
        Group::Exclusions,
    ] {
        assert!(custom.custom(group));
        custom.reset(group);
        assert!(!custom.custom(group));
        if !matches!(group, Group::Exclusions) {
            assert_eq!(custom.apply(loaded.clone()).exclusions, empty);
        }
    }
    assert_eq!(custom, Overrides::default());
    assert_eq!(loaded, saved);
    let changed = Options {
        compression: Compression::Store,
        encrypt_names: false,
        ..saved
    };
    assert_eq!(custom.apply(changed.clone()), changed);
}

#[test]
fn cancelled_and_failed_jobs_never_publish_or_remove_existing_files() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("one");
    fs::write(&input, [1; 10000]).unwrap();
    let out = dir.path().join("out.zip");
    let cancelled = Progress::default();
    cancelled.cancel();
    assert!(
        prepare(
            &mut collect(std::slice::from_ref(&input)),
            &Exclusions::default(),
            &mut HashSet::new(),
            &out,
            &cancelled
        )
        .is_err()
    );
    for mode in 0..4 {
        let task = job(
            scan(std::slice::from_ref(&input), &out),
            &out,
            Options::default(),
            None,
        );
        let stage = Staging::new(&out).unwrap();
        match mode {
            0 => task.progress.cancel(),
            1 => fs::write(&input, "changed").unwrap(),
            2 => {
                fs::remove_file(&input).unwrap();
                fs::write(&input, "new").unwrap();
            }
            _ => fs::write(&out, "prior").unwrap(),
        }
        assert!(task.run(stage).is_err());
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            if mode == 3 { 2 } else { 1 }
        );
    }
    assert_eq!(fs::read(&out).unwrap(), b"prior");
    assert!(Staging::new(&out).is_err());
}

fn external(path: &Path, password: Option<&str>) {
    let Some(bin) = std::env::var_os("READYDROP_TEST_EXTRACTOR") else {
        return;
    };
    use std::process::{Command, Stdio};
    let mut child = Command::new(bin)
        .arg("t")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    if let Some(value) = password {
        writeln!(child.stdin.take().unwrap(), "{value}").unwrap();
    }
    assert!(
        child.wait().unwrap().success(),
        "independent extraction failed for {}",
        path.display()
    );
}

#[test]
fn seven_zip_non_power_of_two_streams_keep_distant_matches_decodable() {
    let dir = tempdir().unwrap();
    let mut inputs = Vec::new();
    for distance in [37_000, 55_000] {
        let path = dir.path().join(format!("offset-{distance}"));
        let mut bytes = vec![0; distance];
        for (i, b) in bytes[..2048].iter_mut().enumerate() {
            *b = (i % 251 + 1) as u8;
        }
        bytes.extend_from_within(..2048);
        fs::write(&path, bytes).unwrap();
        inputs.push(path);
    }
    for compression in [
        Compression::Fast,
        Compression::Balanced,
        Compression::Maximum,
    ] {
        let output = dir.path().join(format!("{compression:?}.7z"));
        let options = Options {
            format: Format::SevenZip,
            compression,
            ..Default::default()
        };
        job(scan(&inputs, &output), &output, options, None)
            .run(Staging::new(&output).unwrap())
            .unwrap();
        external(&output, None);
        let mut reader = sevenz_rust2::ArchiveReader::open(&output, Default::default()).unwrap();
        for path in &inputs {
            let name = path.file_name().unwrap().to_str().unwrap();
            let decoded = reader.read_file(name).unwrap();
            assert!(decoded == fs::read(path).unwrap(), "{compression:?} {name}");
        }
    }
}

#[test]
fn both_writers_round_trip_all_levels_and_require_password_when_requested() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("نمونه");
    let other = dir.path().join("other");
    fs::create_dir_all(folder.join("empty")).unwrap();
    fs::create_dir_all(&other).unwrap();
    let a = folder.join("notes.txt");
    let b = other.join("notes.txt");
    let bytes = "متن تست".repeat(2000);
    fs::write(&a, &bytes).unwrap();
    fs::write(&b, "second").unwrap();
    fs::write(folder.join(PLATFORM_RULES[0]), "hidden").unwrap();
    let secret = Zeroizing::new(uuid::Uuid::new_v4().to_string());
    for format in [Format::Zip, Format::SevenZip] {
        for compression in [
            Compression::Store,
            Compression::Fast,
            Compression::Balanced,
            Compression::Maximum,
        ] {
            for protection in [Protection::Off, Protection::Ask] {
                let encrypted = protection == Protection::Ask;
                let output = folder.join(format!("test.{}", format.extension()));
                let options = Options {
                    format,
                    compression,
                    protection,
                    ..Default::default()
                };
                let plan = scan(&[a.clone(), b.clone(), folder.clone()], &output);
                assert_eq!(plan.files, 2);
                let task = job(plan, &output, options, encrypted.then(|| secret.clone()));
                let progress = task.progress.clone();
                let size = task.run(Staging::new(&output).unwrap()).unwrap();
                assert_eq!(size, fs::metadata(&output).unwrap().len());
                assert_eq!(
                    progress.bytes.load(Ordering::Relaxed),
                    bytes.len() as u64 + 6
                );
                match format {
                    Format::Zip => {
                        let mut reader =
                            zip::ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
                        assert!(
                            reader
                                .file_names()
                                .any(|n| n.is_ok_and(|s| s == "نمونه/empty/"))
                        );
                        assert_eq!(reader.len(), 4);
                        if encrypted {
                            assert!(reader.by_name("نمونه/notes.txt").is_err());
                            assert!(
                                reader
                                    .by_name_decrypt("نمونه/notes.txt", b"incorrect")
                                    .is_err()
                            );
                        }
                        let mut data = String::new();
                        reader
                            .by_name_decrypt("نمونه/notes.txt", secret.as_bytes())
                            .unwrap()
                            .read_to_string(&mut data)
                            .unwrap();
                        assert_eq!(data, bytes);
                    }
                    Format::SevenZip => {
                        use sevenz_rust2::{ArchiveReader, Password};
                        if encrypted {
                            assert!(ArchiveReader::open(&output, Password::empty()).is_err());
                            assert!(ArchiveReader::open(&output, "incorrect".into()).is_err());
                        }
                        let mut reader = ArchiveReader::open(
                            &output,
                            if encrypted {
                                secret.as_str().into()
                            } else {
                                Password::empty()
                            },
                        )
                        .unwrap();
                        assert_eq!(reader.archive().files.len(), 4);
                        assert_eq!(
                            reader.read_file("نمونه/notes.txt").unwrap(),
                            bytes.as_bytes()
                        );
                    }
                }
                external(&output, encrypted.then_some(secret.as_str()));
                fs::remove_file(output).unwrap();
            }
        }
    }
}

#[test]
fn same_names_are_disambiguated_after_rules_and_7z_can_list_encrypted_contents() {
    let dir = tempdir().unwrap();
    let left = dir.path().join("left");
    let right = dir.path().join("right");
    for d in [&left, &right] {
        fs::create_dir(d).unwrap();
        fs::write(d.join("a.txt"), "test").unwrap();
    }
    let out = dir.path().join("open.7z");
    let plan = scan(&[left.join("a.txt"), right.join("a.txt")], &out);
    assert_eq!(plan.entries[1].name, "a (2).txt");
    assert!(plan.notices[0].reason.contains("a (2).txt"));
    let options = Options {
        format: Format::SevenZip,
        protection: Protection::Ask,
        encrypt_names: false,
        ..Default::default()
    };
    let secret = Zeroizing::new(uuid::Uuid::new_v4().to_string());
    job(plan, &out, options, Some(secret.clone()))
        .run(Staging::new(&out).unwrap())
        .unwrap();
    let mut reader = sevenz_rust2::ArchiveReader::open(&out, Default::default()).unwrap();
    assert_eq!(reader.archive().files[1].name, "a (2).txt");
    assert!(reader.read_file("a.txt").is_err());
    external(&out, Some(&secret));
}

#[test]
fn storage_errors_never_downgrade_encryption() {
    let secret = Zeroizing::new(uuid::Uuid::new_v4().to_string());
    assert!(confirmed("", "").is_err());
    assert!(confirmed(&secret, "").is_err());
    let pw = resolve_password(Protection::Saved, None, || Ok(secret.to_string()))
        .unwrap()
        .unwrap();
    assert!(pw.as_str() == secret.as_str());
    for error in [
        keyring::Error::NoEntry,
        keyring::Error::NoStorageAccess(io::Error::other("locked").into()),
        keyring::Error::PlatformFailure(io::Error::other("offline").into()),
    ] {
        assert!(resolve_password(Protection::Saved, None, || Err(error)).is_err());
    }
    let dir = tempdir().unwrap();
    let path = dir.path().join("test");
    fs::write(&path, "content").unwrap();
    let output = dir.path().join("private.zip");
    let options = Options {
        protection: Protection::Saved,
        ..Default::default()
    };
    assert!(
        !serde_json::to_string(&options)
            .unwrap()
            .contains(secret.as_str())
    );
    assert!(
        job(scan(&[path], &output), &output, options, None)
            .run(Staging::new(&output).unwrap())
            .is_err()
    );
    assert!(!output.exists());
}

#[test]
fn abandoned_partial_cleanup_checks_the_original_identity() {
    let dir = tempdir().unwrap();
    let output = dir.path().join("archive.zip");
    let stage = Staging::new(&output).unwrap();
    let partial = stage.partial.clone();
    let path = fs::read_dir(dir.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::rename(&path, dir.path().join("moved")).unwrap();
    fs::write(&path, "someone else").unwrap();
    drop(stage);
    partial.clean();
    assert_eq!(fs::read(path).unwrap(), b"someone else");
}

#[test]
fn oversized_encrypted_7z_is_rejected_before_streaming() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("large");
    fs::File::create(&path)
        .unwrap()
        .set_len(1_u64 << 32)
        .unwrap();
    let plan = scan(&[path], &dir.path().join("large.7z"));
    let mut options = Options {
        format: Format::SevenZip,
        protection: Protection::Ask,
        ..Default::default()
    };
    assert!(plan.validate(&options).is_err());
    options.format = Format::Zip;
    assert!(plan.validate(&options).is_ok());
}

#[test]
#[ignore = "streams more than 4 GiB through the ZIP writer"]
fn zip64_large_file_is_readable() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("large");
    let len = (1_u64 << 32) + 1;
    fs::File::create(&path).unwrap().set_len(len).unwrap();
    let output = dir.path().join("large.zip");
    let task = job(
        scan(&[path], &output),
        &output,
        Options {
            compression: Compression::Fast,
            ..Default::default()
        },
        None,
    );
    task.run(Staging::new(&output).unwrap()).unwrap();
    let mut reader = zip::ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
    assert_eq!(reader.by_name("large").unwrap().size(), len);
    external(&output, None);
}

#[test]
#[ignore = "requires an unlocked OS credential store"]
fn native_credential_round_trip_in_an_isolated_account() {
    let account = uuid::Uuid::new_v4().to_string();
    let entry = keyring::Entry::new("com.madebydaniz.readydrop.test", &account).unwrap();
    let first = Secret::new(uuid::Uuid::new_v4().to_string());
    let second = Secret::new(uuid::Uuid::new_v4().to_string());
    entry.set_password(&first).map_err(storage_error).unwrap();
    let resolved = resolve_password(Protection::Saved, None, || entry.get_password());
    let update = entry.set_password(&second);
    let next = resolve_password(Protection::Saved, None, || entry.get_password());
    entry.delete_credential().map_err(storage_error).unwrap();
    update.map_err(storage_error).unwrap();
    assert!(resolved.unwrap().unwrap() == first);
    assert!(next.unwrap().unwrap() == second);
    assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
}

#[gpui::test]
fn interrupted_encrypted_job_recovers_without_resuming_or_saving_secrets(
    cx: &mut gpui::TestAppContext,
) {
    use crate::{ShelfWindow, app::recovery};
    let dir = tempdir().unwrap();
    let db = dir.path().join("history.json");
    let prefs = dir.path().join("archives.json");
    let input = dir.path().join("input");
    let output = dir.path().join("output.zip");
    fs::write(&input, "data").unwrap();
    let stage = Staging::new(&output).unwrap();
    let password = Secret::new(uuid::Uuid::new_v4().to_string());
    let task = job(
        scan(std::slice::from_ref(&input), &output),
        &output,
        Options {
            protection: Protection::Ask,
            ..Default::default()
        },
        Some(password.clone()),
    );
    let mut defaults = Defaults::load(prefs.clone());
    defaults.save(task.options.clone()).unwrap();
    cx.update(|c| recovery::install(c, db.clone()));
    let (view, panel) = cx.add_window_view(ShelfWindow::new);
    let id = panel.update(|w, c| {
        view.update(c, |s, c| {
            s.collect(std::slice::from_ref(&input), w, c);
            s.archive = Overrides {
                compression: Some(Compression::Fast),
                ..Default::default()
            };
            s.retry = Some(Retry {
                options: task.options.clone(),
                output: output.clone(),
                inputs: vec![
                    RetryInput::capture(&collect(std::slice::from_ref(&input))[0]).unwrap(),
                ],
                include: HashSet::from([input.clone()]),
                partial: stage.partial.clone(),
            });
            recovery::checkpoint(s, c);
            s.history_id
        })
    });
    panel.run_until_parked();
    let copy = dir.path().join("interrupted.json");
    fs::copy(&db, &copy).unwrap();
    let rows: serde_json::Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    let retry = &rows[0]["retry"];
    assert_eq!(rows[0]["paths"], serde_json::json!([input]));
    assert_eq!(retry["output"], output.to_str().unwrap());
    assert_eq!(retry["inputs"][0]["path"], input.to_str().unwrap());
    assert_eq!(retry["include"], serde_json::json!([input]));
    assert!(retry["partial"]["path"].is_string());
    for file in [db, prefs] {
        assert!(
            !fs::read_to_string(file)
                .unwrap()
                .contains(password.as_str())
        );
    }
    drop(view);
    panel.update(|w, _| w.remove_window());
    cx.run_until_parked();
    cx.update(|c| {
        recovery::install(c, copy);
        assert!(recovery::recover(c));
    });
    cx.run_until_parked();
    cx.update(|c| {
        assert_eq!(c.windows().len(), 1);
        let s = c.windows()[0]
            .downcast::<ShelfWindow>()
            .unwrap()
            .read(c)
            .unwrap();
        assert_eq!(s.history_id, id);
        assert_eq!(s.archive.compression, Some(Compression::Fast));
        assert!(s.running.is_none());
        let retry = s.retry.as_ref().unwrap();
        assert_eq!(retry.options.protection, Protection::Ask);
        assert_eq!(retry.inputs[0].path, input);
        assert_eq!(retry.output, output);
    });
    let moved = dir.path().join("renamed.txt");
    fs::rename(&input, &moved).unwrap();
    fs::write(&input, "replacement").unwrap();
    let extra = dir.path().join("extra");
    fs::write(&extra, "new").unwrap();
    cx.update(|c| {
        let owner = c.windows()[0].downcast::<ShelfWindow>().unwrap();
        owner
            .update(c, |s, w, cx| {
                s.shelf.add(&[extra]);
                s.shelf.apply_scan(s.shelf.scan()());
                ui::open(w, false, true, cx);
            })
            .unwrap();
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(150));
    cx.run_until_parked();
    cx.update(|c| {
        let owner = c.windows()[0].downcast::<ShelfWindow>().unwrap();
        let panel = owner.read(c).unwrap().panel::<ui::Panel>();
        panel.read(c).check_retry(&moved, &output, c);
    });
    assert!(!output.exists());
    assert!(fs::read_dir(dir.path()).unwrap().all(|e| {
        !e.unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "part")
    }));
}

#[cfg(unix)]
#[test]
#[ignore = "requires an independent 7-Zip extractor"]
fn independent_metadata_extraction() {
    use std::{
        os::unix::fs::PermissionsExt,
        process::Command,
        time::{Duration, UNIX_EPOCH},
    };
    let extractor =
        std::env::var_os("READYDROP_TEST_EXTRACTOR").expect("set READYDROP_TEST_EXTRACTOR to 7zz");
    let dir = tempdir().unwrap();
    let root = dir.path().join("Atlas");
    fs::create_dir_all(root.join("empty")).unwrap();
    let modified = UNIX_EPOCH + Duration::from_secs(1_705_313_357);
    let entries = [
        ("report.txt", 0o644, Some("metadata test\n")),
        ("run.sh", 0o755, Some("#!/bin/sh\nexit 0\n")),
        ("empty", 0o755, None),
        ("", 0o755, None),
    ];
    for (name, mode, body) in entries {
        let path = root.join(name);
        if let Some(text) = body {
            fs::write(&path, text).unwrap();
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        fs::File::open(path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    }
    for format in [Format::Zip, Format::SevenZip] {
        let out = dir.path().join(format!("Atlas.{}", format.extension()));
        let target = dir.path().join(format.extension());
        fs::create_dir(&target).unwrap();
        job(
            scan(std::slice::from_ref(&root), &out),
            &out,
            Options {
                format,
                ..Default::default()
            },
            None,
        )
        .run(Staging::new(&out).unwrap())
        .unwrap();
        let result = Command::new(&extractor)
            .current_dir(&target)
            .arg("x")
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "extraction failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let extracted = target.join("Atlas");
        assert_eq!(fs::read_dir(&extracted).unwrap().count(), 3);
        for (name, mode, body) in entries {
            let path = extracted.join(name);
            let meta = fs::metadata(&path).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, mode, "{format:?} {name}");
            let actual = meta.modified().unwrap();
            let delta = actual
                .duration_since(modified)
                .unwrap_or_else(|e| e.duration());
            assert!(
                delta
                    <= if format == Format::Zip {
                        Duration::from_secs(2)
                    } else {
                        Duration::from_nanos(100)
                    },
                "{format:?} {name} {actual:?}"
            );
            if let Some(text) = body {
                assert_eq!(fs::read_to_string(path).unwrap(), text);
            } else {
                assert!(meta.is_dir());
            }
        }
        assert_eq!(fs::read_dir(extracted.join("empty")).unwrap().count(), 0);
    }
}

fn native_component() -> std::ffi::OsString {
    use std::ffi::OsString;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(vec![b'x', 0xff])
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[0x78, 0xd800])
    }
}

#[test]
fn retry_preserves_native_path_units() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("input");
    fs::write(&input, "data").unwrap();
    let stage = Staging::new(&dir.path().join("out.zip")).unwrap();
    let mut source = collect(&[input]).remove(0);
    let folder = dir.path().join(native_component());
    source.path = folder.join("ok.txt");
    let retry = Retry {
        options: Options::default(),
        inputs: vec![RetryInput::capture(&source).unwrap()],
        output: folder.join("out.zip"),
        include: HashSet::from([source.path.clone()]),
        partial: stage.partial.clone(),
    };
    let mut stored = serde_json::to_value(&retry).unwrap();
    stored["partial"]["path"] = serde_json::to_value(folder.as_os_str()).unwrap();
    let loaded: Retry = serde_json::from_slice(&serde_json::to_vec(&stored).unwrap()).unwrap();
    assert_eq!(loaded.inputs[0].path, source.path);
    assert_eq!(
        loaded.inputs[0].identity,
        source.reference.identity().unwrap()
    );
    assert_eq!(loaded.output, retry.output);
    assert_eq!(loaded.include, retry.include);
    assert_eq!(serde_json::to_value(loaded).unwrap(), stored);
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn native_paths_survive_retry_snapshot_and_write(cx: &mut gpui::TestAppContext) {
    use crate::{ShelfWindow, app::recovery};
    let dir = tempdir().unwrap();
    let folder = dir.path().join(native_component());
    assert!(folder.to_str().is_none());
    fs::create_dir(&folder).unwrap();
    let input = folder.join("ok.txt");
    let output = folder.join("trial.zip");
    fs::write(&input, "data").unwrap();
    let stage = Staging::new(&output).unwrap();
    let db = dir.path().join("history.json");
    cx.update(|c| recovery::install(c, db.clone()));
    let (view, panel) = cx.add_window_view(ShelfWindow::new);
    panel.update(|_, c| {
        view.update(c, |s, c| {
            s.shelf.add(std::slice::from_ref(&input));
            s.shelf.apply_scan(s.shelf.scan()());
            s.retry = Some(Retry {
                options: Options::default(),
                inputs: vec![RetryInput::capture(&s.shelf.items[0].source()).unwrap()],
                output: output.clone(),
                include: HashSet::from([input.clone()]),
                partial: stage.partial.clone(),
            });
            recovery::checkpoint(s, c);
        })
    });
    panel.run_until_parked();
    let saved: Vec<crate::history::SavedShelf> =
        serde_json::from_slice(&fs::read(db).unwrap()).unwrap();
    let retry = saved[0].retry.as_ref().unwrap();
    assert_eq!(saved[0].paths[0], input);
    assert_eq!(retry.inputs[0].path, input);
    assert_eq!(retry.output, output);
    assert!(retry.include.contains(&input));
    assert_eq!(
        retry.inputs[0].identity,
        saved[0].references[0].identity().unwrap()
    );
    assert_eq!(
        serde_json::to_value(&retry.partial).unwrap(),
        serde_json::to_value(&stage.partial).unwrap()
    );
    let mut shelf = Shelf::default();
    shelf.add(&saved[0].paths);
    shelf.items[0].reference = saved[0].references[0].clone();
    let (mut sources, mut include) = retry.restore(&shelf).unwrap();
    let plan = prepare(
        &mut sources,
        &retry.options.exclusions,
        &mut include,
        &retry.output,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(plan.entries[0].name, "ok.txt");
    job(plan, &retry.output, retry.options.clone(), None)
        .run(stage)
        .unwrap();
    assert!(output.exists());
    assert!(
        prepare(
            &mut collect(&[folder]),
            &Exclusions::default(),
            &mut HashSet::new(),
            &output,
            &Progress::default()
        )
        .is_err()
    );
}

#[test]
fn unreadable_store_survives_startup_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    fs::write(&path, b"{truncated").unwrap();
    assert!(
        Defaults::load(path.clone())
            .save(Options::default())
            .is_err()
    );
    assert_eq!(fs::read(path).unwrap(), b"{truncated");
}

#[test]
fn archive_defaults_round_trip_through_startup_and_two_restarts() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("archives.json");
    let other = dir.path().join("appearance.json");
    let _ = crate::app::profile::acquire(dir.path()).unwrap().unwrap();
    fs::write(&other, b"{}").unwrap();
    let original = serde_json::json!({
        "external":{"mode":42},
        "exclusions":{"extension":[12,34],"rules":[
            {"pattern":"a","enabled":true,"tag":"first"},
            {"pattern":"b","enabled":false,"tag":"second"}]}
    });
    fs::write(&path, original.to_string()).unwrap();
    {
        let _owned = crate::app::profile::acquire(dir.path()).unwrap().unwrap();
        let mut settings = Defaults::load(path.clone());
        assert!(settings.error.is_none());
        let mut change = settings.options.clone();
        change.compression = Compression::Maximum;
        settings.save(change).unwrap();
    }
    for turn in 0..2 {
        let _owned = crate::app::profile::acquire(dir.path()).unwrap().unwrap();
        let mut settings = Defaults::load(path.clone());
        assert_eq!(settings.options.compression, Compression::Maximum);
        assert_eq!(fs::read(&other).unwrap(), b"{}");
        let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["external"], original["external"]);
        assert_eq!(
            value["exclusions"]["extension"],
            original["exclusions"]["extension"]
        );
        let rules = &value["exclusions"]["rules"];
        if turn == 0 {
            assert_eq!(rules, &original["exclusions"]["rules"]);
            let mut change = settings.options.clone();
            change.exclusions.rules.remove(0);
            change.exclusions.rules.push(Rule::new("c"));
            settings.save(change).unwrap();
        } else {
            assert_eq!(rules[0]["tag"], "second");
            assert!(rules[1].get("tag").is_none());
        }
    }
}

#[test]
fn stale_archive_preferences_never_replace_another_writer() {
    let mut failures = Vec::new();
    for case in [
        "repaired",
        "removed",
        "appeared",
        "read-only",
        "broken",
        "future",
        "failed",
    ] {
        let dir = tempdir().unwrap();
        let path = dir.path().join("archives.json");
        let schema = dir.path().join("profile-schema.json");
        if case != "appeared" && case != "failed" {
            fs::write(&path, b"{}").unwrap();
        }
        let lock = crate::app::profile::acquire(dir.path()).unwrap().unwrap();
        let mut settings = Defaults::load(path.clone());
        let prior = settings.options.clone();
        let mut change = prior.clone();
        change.compression = Compression::Maximum;
        match case {
            "repaired" | "appeared" => fs::write(&path, br#"{"other":17}"#).unwrap(),
            "removed" => fs::remove_file(&path).unwrap(),
            "broken" => fs::write(&path, b"{").unwrap(),
            "future" => fs::write(&schema, b"999").unwrap(),
            "failed" => fs::create_dir(&path).unwrap(),
            _ => {
                let mut p = fs::metadata(&path).unwrap().permissions();
                p.set_readonly(true);
                fs::set_permissions(&path, p).unwrap();
            }
        }
        let expected = fs::read(&path).ok();
        let result = settings.save(change.clone());
        if result.is_ok() || settings.options != prior || fs::read(&path).ok() != expected {
            failures.push(case);
            continue;
        }
        drop(lock);
        if matches!(case, "future" | "broken") {
            assert!(crate::app::profile::acquire(dir.path()).is_err());
            assert_eq!(fs::read(&path).ok(), expected);
            continue;
        }
        if case == "failed" {
            fs::remove_dir(&path).unwrap();
        }
        if case == "read-only" {
            continue;
        }
        let _owned = crate::app::profile::acquire(dir.path()).unwrap().unwrap();
        let mut fresh = Defaults::load(path.clone());
        fresh.save(change.clone()).unwrap();
        assert_eq!(Defaults::load(path.clone()).options, change);
        if matches!(case, "repaired" | "appeared") {
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap()["other"],
                17
            );
        }
    }
    assert!(failures.is_empty(), "silently overwritten: {failures:?}");
}
