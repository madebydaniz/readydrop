use super::{destination::Outcome, rename::rename_new};
use crate::{i18n::tr, identity::Identity, shelf::Source};
use regex::{NoExpand, Regex, RegexBuilder};
use std::{
    collections::{HashMap, HashSet},
    io,
    ops::Range,
    path::{Path, PathBuf},
};

pub enum Rule<'a> {
    Format {
        pattern: &'a str,
        start: u64,
        date: &'a str,
    },
    Replace {
        find: Regex,
        with: &'a str,
    },
}

#[derive(Clone, Copy)]
pub enum Variable {
    Original,
    Counter,
    Date,
}

impl Variable {
    fn names(self) -> [&'static str; 3] {
        match self {
            Self::Original => ["#original", "#original", "#اصلی"],
            Self::Counter => ["#counter", "#zahler", "#شمارنده"],
            Self::Date => ["#date", "#datum", "#تاریخ"],
        }
    }

    pub fn localized(self, language: &str) -> &'static str {
        let [en, de, fa] = self.names();
        match language {
            "de" => de,
            "fa" => fa,
            _ => en,
        }
    }
}

pub fn variables(pattern: &str) -> impl Iterator<Item = (Range<usize>, Variable)> {
    pattern.match_indices('#').filter_map(move |(i, _)| {
        [Variable::Original, Variable::Counter, Variable::Date]
            .into_iter()
            .flat_map(|var| var.names().map(|name| (name, var)))
            .chain([("#zähler", Variable::Counter)])
            .find_map(|(key, var)| {
                pattern[i..]
                    .starts_with(key)
                    .then_some((i..i + key.len(), var))
            })
    })
}

impl<'a> Rule<'a> {
    pub fn replace(find: &str, with: &'a str, case_sensitive: bool) -> Result<Self, String> {
        let find = RegexBuilder::new(&regex::escape(find))
            .case_insensitive(!case_sensitive)
            .build()
            .map_err(|_| tr("rename-invalid"))?;
        Ok(Self::Replace { find, with })
    }

    pub fn preview(&self, sources: &[Source]) -> Result<Vec<PathBuf>, String> {
        let targets = sources
            .iter()
            .enumerate()
            .map(|(index, source)| self.target(source, index))
            .collect::<Result<Vec<_>, _>>()?;
        let Self::Format {
            pattern,
            start,
            date,
        } = *self
        else {
            return Ok(targets);
        };
        if !variables(pattern).any(|(_, var)| matches!(var, Variable::Date)) {
            return Ok(targets);
        }

        // A batch shares a timestamp. Number only names that collide in the same folder.
        let mut counts = HashMap::new();
        for path in &targets {
            *counts.entry(path).or_insert(0usize) += 1;
        }
        if counts.len() == targets.len() {
            return Ok(targets);
        }
        let numbered = Rule::Format {
            pattern: &format!("{pattern}_#counter"),
            start,
            date,
        };
        targets
            .iter()
            .enumerate()
            .map(|(index, path)| {
                if counts[path] > 1 {
                    numbered.target(&sources[index], index)
                } else {
                    Ok(path.clone())
                }
            })
            .collect()
    }

    fn target(&self, source: &Source, index: usize) -> Result<PathBuf, String> {
        let path = &source.path;
        let stem = if source.directory {
            path.file_name()
        } else {
            path.file_stem()
        }
        .and_then(|s| s.to_str())
        .ok_or_else(|| tr("rename-invalid"))?;
        let mut name = self.expand(stem, index)?;
        if name.trim().is_empty() || matches!(name.as_str(), "." | "..") {
            return Err(tr("rename-invalid"));
        }
        if !source.directory
            && let Some(ext) = path.extension()
        {
            name.push('.');
            name.push_str(ext.to_str().ok_or_else(|| tr("rename-invalid"))?);
        }
        if !valid(&name) {
            return Err(tr("rename-invalid"));
        }
        Ok(path.with_file_name(&name))
    }

    fn expand(&self, stem: &str, index: usize) -> Result<String, String> {
        Ok(match *self {
            Self::Replace { ref find, .. } if find.as_str().is_empty() => stem.to_owned(),
            Self::Replace { ref find, with } => find.replace_all(stem, NoExpand(with)).into_owned(),
            Self::Format {
                pattern,
                start,
                date,
            } => {
                let mut text = String::new();
                let mut pos = 0;
                for (range, var) in variables(pattern) {
                    text.push_str(&pattern[pos..range.start]);
                    match var {
                        Variable::Original => text.push_str(stem),
                        Variable::Date => text.push_str(date),
                        Variable::Counter => text.push_str(
                            &start
                                .checked_add(index as u64)
                                .ok_or_else(|| tr("rename-invalid-start"))?
                                .to_string(),
                        ),
                    }
                    pos = range.end;
                }
                text.push_str(&pattern[pos..]);
                text
            }
        })
    }
}

pub fn duplicate(targets: &[PathBuf]) -> bool {
    let mut seen = HashSet::new();
    targets.iter().any(|target| !seen.insert(target))
}

fn valid(name: &str) -> bool {
    if name.contains(['/', '\\', '\0']) || name.chars().any(char::is_control) {
        return false;
    }
    if cfg!(windows) {
        let base = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let device = base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"));
        return !name.ends_with([' ', '.'])
            && !name.contains([':', '*', '?', '"', '<', '>', '|'])
            && !matches!(
                base.as_str(),
                "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
            )
            && !device.is_some_and(|s| {
                matches!(
                    s,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
    }
    true
}

pub fn inaccessible(sources: &[Source]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    sources
        .iter()
        .filter_map(|s| s.path.parent())
        .filter(|p| seen.insert(*p))
        .filter(|dir| {
            #[cfg(unix)]
            {
                use rustix::fs::{Access, access};
                access(*dir, Access::WRITE_OK | Access::EXEC_OK)
                    .is_err_and(|e| io::Error::from(e).kind() == io::ErrorKind::PermissionDenied)
            }
            #[cfg(windows)]
            {
                // The read-only attribute on a Windows folder does not describe its ACL.
                dir.read_dir()
                    .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
            }
        })
        .map(Path::to_owned)
        .collect()
}

struct Change<'a> {
    source: &'a Source,
    id: Identity,
    current: PathBuf,
    target: &'a Path,
    stage: bool,
}

impl Change<'_> {
    fn move_to(&mut self, to: &Path) -> Result<PathBuf, String> {
        if Identity::at(&self.current).map(|p| p.0).ok().as_ref() != Some(&self.id) {
            return Err(tr("missing"));
        }
        rename_new(&self.current, to).map_err(|e| format!("{} — {e}", self.current.display()))?;
        Ok(std::mem::replace(&mut self.current, to.to_owned()))
    }
}

fn prepare<'a>(sources: &'a [Source], targets: &'a [PathBuf]) -> Result<Vec<Change<'a>>, String> {
    if sources.len() != targets.len() || duplicate(targets) {
        return Err(tr("rename-conflict"));
    }
    let mut changes = Vec::new();
    let mut moving = HashMap::new();
    for (source, target) in sources.iter().zip(targets) {
        if &source.path == target {
            continue;
        }
        let path = &source.path;
        let (id, _) = Identity::at(path).map_err(|e| e.to_string())?;
        if source.resolve().as_ref() != Some(path)
            || source.reference.identity().as_ref() != Some(&id)
            || path.parent() != target.parent()
        {
            return Err(format!("{} — {}", path.display(), tr("missing")));
        }
        moving.insert(path.as_path(), changes.len());
        changes.push(Change {
            source,
            id,
            current: path.clone(),
            target,
            stage: false,
        });
    }
    // Only overlapping names (including case-only changes) need a temporary hop.
    for i in 0..changes.len() {
        let target = changes[i].target;
        match Identity::at(target) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
            Ok((id, _)) => {
                let index = moving.get(target).copied().unwrap_or(i);
                let change = &mut changes[index];
                if change.id != id {
                    return Err(format!("{} — {}", tr("rename-conflict"), target.display()));
                }
                change.stage = true;
            }
        }
    }
    Ok(changes)
}

pub fn run(sources: &[Source], targets: &[PathBuf]) -> Outcome {
    let mut outcome = Outcome::default();
    let changes = match prepare(sources, targets) {
        Ok(changes) => changes,
        Err(e) => {
            outcome.errors.push(e);
            return outcome;
        }
    };
    execute(changes)
}

fn execute(mut changes: Vec<Change<'_>>) -> Outcome {
    let mut outcome = Outcome::default();
    let mut undo = Vec::new();
    // Finish children before renaming their parent. Undo in the opposite order.
    let mut steps = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        let depth = std::cmp::Reverse(change.current.components().count());
        if change.stage {
            steps.push((depth, false, index));
        }
        steps.push((depth, true, index));
    }
    steps.sort_unstable();
    for &(_, publish, index) in &steps {
        let change = &mut changes[index];
        let to = if publish {
            change.target.to_owned()
        } else {
            change
                .current
                .with_file_name(format!(".readydrop-{}", uuid::Uuid::new_v4()))
        };
        match change.move_to(&to) {
            Ok(previous) => undo.push((index, previous)),
            Err(error) => {
                outcome.errors.push(error);
                for (i, path) in undo.into_iter().rev() {
                    if let Err(e) = changes[i].move_to(&path) {
                        outcome.errors.push(e);
                    }
                }
                break;
            }
        }
    }
    // Record parents first so a renamed child gets its final path.
    for (_, publish, index) in steps.into_iter().rev() {
        let change = &changes[index];
        if publish && change.current != change.source.path {
            let actual = outcome
                .relocated(&change.current)
                .unwrap_or_else(|| change.current.clone());
            outcome.record(change.source, actual);
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::Shelf;
    use std::fs;

    fn batch(paths: &[PathBuf]) -> Shelf {
        let mut shelf = Shelf::default();
        shelf.add(paths);
        shelf.apply_scan(shelf.scan()());
        shelf
    }

    fn format(pattern: &str, start: u64) -> Rule<'_> {
        Rule::Format {
            pattern,
            start,
            date: "2026-12-15 22-24-21 +0000",
        }
    }

    #[test]
    fn variables_are_localized_literal_and_follow_the_selection() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = ["Foto.#date.jpg", "skip", ".env", "folder.v1"].map(|p| tmp.path().join(p));
        for file in &paths[..3] {
            fs::write(file, "x").unwrap();
        }
        fs::create_dir(&paths[3]).unwrap();
        let mut shelf = batch(&paths);
        for i in [0, 2, 3] {
            shelf.items[i].selected = true;
        }
        let sources = shelf.batch();
        let targets = format("#original_#zahler", 5).preview(&sources).unwrap();
        assert_eq!(
            targets,
            ["Foto.#date_5.jpg", ".env_6", "folder.v1_7"].map(|p| tmp.path().join(p))
        );
        assert_eq!(
            targets,
            format("#original_#counter", 5).preview(&sources).unwrap()
        );
        assert_eq!(
            format("#datum_#zähler", 1).preview(&sources).unwrap()[0],
            tmp.path().join("2026-12-15 22-24-21 +0000_1.jpg")
        );
        assert!(format("#counter", u64::MAX).preview(&sources).is_err());
        assert!(inaccessible(&sources).is_empty());
        assert!(run(&sources, &targets).errors.is_empty());
        assert!(targets.iter().all(|p| p.exists()));
        assert!(paths[1].exists());
    }

    #[test]
    fn rename_date_numbers_only_colliding_targets_and_never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("elsewhere")).unwrap();
        let paths = ["a.png", "b.png", "c.txt", "elsewhere/d.png"].map(|p| tmp.path().join(p));
        for path in &paths {
            fs::write(path, "source").unwrap();
        }
        let sources = batch(&paths).batch();
        let targets = format("neu_#datum", 5).preview(&sources).unwrap();
        let prefix = "neu_2026-12-15 22-24-21 +0000";
        assert_eq!(targets[0], tmp.path().join(format!("{prefix}_5.png")));
        assert_eq!(targets[1], tmp.path().join(format!("{prefix}_6.png")));
        assert_eq!(targets[2], tmp.path().join(format!("{prefix}.txt")));
        assert_eq!(
            targets[3],
            tmp.path().join(format!("elsewhere/{prefix}.png"))
        );
        assert_eq!(targets, format("neu_#date", 5).preview(&sources).unwrap());
        fs::write(&targets[1], "keep").unwrap();
        assert!(!run(&sources, &targets).errors.is_empty());
        assert!(paths.iter().all(|p| p.exists()));
        assert_eq!(fs::read_to_string(&targets[1]).unwrap(), "keep");
    }

    #[test]
    fn replace_only_stems_and_allow_deletion_and_no_match() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = ["log.a.log", "b.txt"].map(|p| tmp.path().join(p));
        for file in &paths {
            fs::write(file, "x").unwrap();
        }
        let sources = batch(&paths).batch();
        let targets = Rule::replace("log.", "", false)
            .unwrap()
            .preview(&sources)
            .unwrap();
        assert_eq!(targets, [tmp.path().join("a.log"), paths[1].clone()]);
        assert!(run(&sources, &targets).errors.is_empty());
        assert!(targets.iter().all(|p| p.exists()));
        assert_eq!(
            Rule::replace("", "x", false)
                .unwrap()
                .preview(&sources)
                .unwrap(),
            paths
        );
    }

    #[test]
    fn rename_matches_unicode_case_without_interpreting_patterns_or_replacements() {
        let replace = |sensitive| {
            Rule::replace("ü.", "$1", sensitive)
                .unwrap()
                .expand("Ü.ü.Üx", 0)
                .unwrap()
        };
        assert_eq!(replace(false), "$1$1Üx");
        assert_eq!(replace(true), "Ü.$1Üx");
    }

    #[test]
    fn invalid_or_duplicate_targets_and_stale_sources_never_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = ["a.txt", "b.txt"].map(|p| tmp.path().join(p));
        for file in &paths {
            fs::write(file, "original").unwrap();
        }
        let sources = batch(&paths).batch();
        for bad in ["", ".", "..", "../x", "dir\\x", "/x", "a\0"] {
            assert!(format(bad, 1).preview(&sources).is_err());
        }
        let duplicate_targets = format("new_#datu", 1).preview(&sources).unwrap();
        assert_eq!(duplicate_targets[0], tmp.path().join("new_#datu.txt"));
        assert!(!run(&sources, &duplicate_targets).errors.is_empty());
        let targets = format("new_#counter", 1).preview(&sources).unwrap();
        fs::write(&targets[1], "keep").unwrap();
        assert!(!run(&sources, &targets).errors.is_empty());
        assert_eq!(fs::read_to_string(&targets[1]).unwrap(), "keep");
        fs::rename(&paths[1], tmp.path().join("other")).unwrap();
        fs::write(&paths[1], "new").unwrap();
        let targets = format("next_#counter", 1).preview(&sources).unwrap();
        assert!(!run(&sources, &targets).errors.is_empty());
        assert!(paths[0].exists() && !targets[0].exists());
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), "new");
    }

    #[test]
    fn swaps_names_and_rolls_back_a_failed_second_step() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = ["2.txt", "1.txt"].map(|p| tmp.path().join(p));
        for (i, p) in paths.iter().enumerate() {
            fs::write(p, i.to_string()).unwrap();
        }
        let sources = batch(&paths).batch();
        let targets = format("#counter", 1).preview(&sources).unwrap();
        assert!(run(&sources, &targets).errors.is_empty());
        assert_eq!(fs::read_to_string(&paths[0]).unwrap(), "1");
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), "0");
        let sources = batch(&paths).batch();
        let next = format("new_#counter", 1).preview(&sources).unwrap();
        let changes = prepare(&sources, &next).unwrap();
        fs::write(&next[1], "late arrival").unwrap();
        assert!(!execute(changes).errors.is_empty());
        assert_eq!(fs::read_to_string(&next[1]).unwrap(), "late arrival");
        assert!(!next[0].exists() && paths.iter().all(|p| p.exists()));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 3);
    }

    #[test]
    fn case_changes_and_matching_names_in_distinct_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = ["left", "right"].map(|p| {
            let dir = tmp.path().join(p);
            fs::create_dir(&dir).unwrap();
            let path = dir.join("photo.txt");
            fs::write(&path, p).unwrap();
            path
        });
        let sources = batch(&paths).batch();
        let targets = format("Photo", 1).preview(&sources).unwrap();
        let outcome = run(&sources, &targets);
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        for (target, expected) in targets.iter().zip(["left", "right"]) {
            assert_eq!(fs::read_to_string(target).unwrap(), expected);
            let actual = fs::read_dir(target.parent().unwrap())
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            assert_eq!(actual.file_name(), "Photo.txt");
        }
    }

    #[cfg(windows)]
    #[test]
    fn rejects_devices_streams_and_trailing_dots_on_windows() {
        for name in [
            "NUL", "con.txt", "a:stream", "dir.", "COM1.png", "LPT2", "file?",
        ] {
            assert!(!valid(name));
        }
        assert!(valid("Console.txt"));
    }

    #[test]
    fn children_follow_renamed_folders_and_are_rebound() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("folder");
        fs::create_dir(&dir).unwrap();
        let file = dir.join("child.txt");
        fs::write(&file, "ok").unwrap();
        let mut shelf = batch(&[dir, file]);
        let sources = shelf.batch();
        let targets = format("n#counter", 1).preview(&sources).unwrap();
        let result = run(&sources, &targets);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        result.update(&mut shelf);
        let path = tmp.path().join("n1/n2.txt");
        assert_eq!(shelf.items[1].source().resolve(), Some(path));
    }
}
