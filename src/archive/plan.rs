use super::{Exclusions, Format, Options, Progress, Protection};
use crate::{i18n::tr, identity::Identity, shelf::Source};
use globset::{GlobBuilder, GlobMatcher};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

struct Matcher {
    rule: String,
    folder: bool,
    path: bool,
    glob: GlobMatcher,
}
impl Matcher {
    fn new(raw: &str) -> Result<Self, String> {
        let invalid = || format!("{} · {raw}", tr("arc-invalid-rule"));
        let pattern = raw.strip_suffix('/').unwrap_or(raw);
        if raw.len() > 256
            || raw.starts_with('!')
            || raw.contains('\\')
            || pattern.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return Err(invalid());
        }
        let glob = GlobBuilder::new(pattern)
            .literal_separator(true)
            .case_insensitive(false)
            .backslash_escape(false)
            .build()
            .map_err(|_| invalid())?
            .compile_matcher();
        Ok(Self {
            rule: raw.into(),
            folder: raw.ends_with('/'),
            path: pattern.contains('/'),
            glob,
        })
    }
    fn matches(&self, name: &str, relative: &str, directory: bool) -> bool {
        (!self.folder || directory) && self.glob.is_match(if self.path { relative } else { name })
    }
}
pub(super) fn validate(pattern: &str) -> Result<(), String> {
    Matcher::new(pattern).map(drop)
}

impl Exclusions {
    fn compile(&self) -> Result<Vec<Matcher>, String> {
        let mut list = Vec::new();
        if self.mac {
            list.extend([".DS_Store", "._*", "__MACOSX/"]);
        }
        if self.git {
            list.push(".git");
        }
        list.extend(
            self.rules
                .iter()
                .filter(|r| r.enabled)
                .map(|r| r.pattern.as_str()),
        );
        list.into_iter().map(Matcher::new).collect()
    }
}

pub(super) struct Entry {
    pub source: PathBuf,
    pub name: String,
    pub id: Identity,
    pub directory: bool,
    pub bytes: u64,
    pub modified: std::time::SystemTime,
    pub attributes: u32,
}
// 7-Zip stores ordinary Unix mode bits above the DOS attributes, flagged with 0x8000.
#[cfg(unix)]
fn attributes(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode() & 0o777;
    let (kind, dos) = if meta.is_dir() {
        (0o040000, 0x10)
    } else {
        (0o100000, 0x20)
    };
    ((kind | mode) << 16) | 0x8000 | dos | u32::from(mode & 0o222 == 0)
}
#[cfg(windows)]
fn attributes(meta: &fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    // Read-only, hidden, system, directory and archive only.
    meta.file_attributes() & 0x37
}

pub(super) struct Notice {
    pub name: String,
    pub path: PathBuf,
    pub reason: String,
    pub optional: bool,
}

#[derive(Default)]
pub(super) struct Plan {
    pub entries: Vec<Entry>,
    pub notices: Vec<Notice>,
    pub bytes: u64,
    pub files: u64,
    pub excluded: usize,
    largest: u64,
}

impl Plan {
    pub fn validate(&self, options: &Options) -> Result<(), String> {
        if self.entries.is_empty() {
            return Err(tr("arc-empty"));
        }
        if options.protection != Protection::Off {
            if self.files == 0 && (options.format == Format::Zip || !options.encrypt_names) {
                return Err(tr("arc-no-content"));
            }
            // sevenz-rust2 0.28 counts encrypted bytes per stream in a u32.
            if options.format == Format::SevenZip && self.largest >= 4_000_000_000 {
                return Err(tr("arc-7z-limit"));
            }
        }
        Ok(())
    }
}

pub(super) fn supported(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_file() || meta.is_dir()
}

pub(super) fn problem(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{} · {error}", super::display_path(path))
}

fn unique(name: &str, folder: bool, used: &mut HashSet<String>) -> String {
    let mut candidate = name.to_owned();
    let (stem, ext) = if !folder
        && let Some(i) = name.rfind('.')
        && i > 0
    {
        name.split_at(i)
    } else {
        (name, "")
    };
    let mut n = 2;
    while !used.insert(candidate.to_lowercase()) {
        candidate = format!("{stem} ({n}){ext}");
        n += 1;
    }
    candidate
}

fn valid_name(path: &Path) -> Result<&str, String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.contains(['\\', '/', ':']) && !n.chars().any(char::is_control))
        .ok_or_else(|| problem(path, tr("arc-unsupported")))
}

struct Walk<'a> {
    rules: Vec<Matcher>,
    include: &'a HashSet<PathBuf>,
    output: &'a Path,
    progress: &'a Progress,
    plan: Plan,
    budget: usize,
    remaining: usize,
}
impl Walk<'_> {
    fn visit(
        &mut self,
        path: &Path,
        relative: &str,
        prefix: &str,
        used: &mut HashSet<String>,
        root: Option<&Source>,
        depth: usize,
    ) -> Result<(), String> {
        self.progress.check().map_err(|e| e.to_string())?;
        self.budget = self
            .budget
            .saturating_sub(path.as_os_str().len() + prefix.len());
        if depth > 128 || self.budget == 0 || self.remaining == 0 {
            return Err(tr("arc-limit"));
        }
        self.remaining -= 1;
        self.progress.files.fetch_add(1, Ordering::Relaxed);
        let (id, meta) = Identity::at(path).map_err(|e| problem(path, e))?;
        let directory = meta.is_dir();
        let name = valid_name(path)?;
        let mut note = |reason, optional, archive_name: &str| {
            self.plan.notices.push(Notice {
                name: format!("{prefix}{archive_name}"),
                path: path.to_owned(),
                reason,
                optional,
            })
        };
        if !supported(&meta) {
            note(tr("arc-unsupported"), false, name);
            self.plan.excluded += 1;
            return Ok(());
        }
        if root.is_some_and(|s| s.resolve().as_deref() != Some(path)) {
            return Err(problem(path, tr("missing")));
        }
        if path == self.output {
            note(tr("arc-output"), false, name);
            self.plan.excluded += 1;
            return Ok(());
        }
        if !self.include.contains(path)
            && let Some(rule) = self
                .rules
                .iter()
                .find(|r| r.matches(name, relative, directory))
        {
            note(rule.rule.clone(), true, name);
            self.plan.excluded += 1;
            return Ok(());
        }
        let mapped = unique(name, directory, used);
        if mapped != name {
            note(format!("{name} → {mapped}"), false, &mapped);
        }
        let internal = format!("{prefix}{mapped}");
        if internal.len() >= 65535 {
            return Err(problem(path, tr("arc-limit")));
        }
        let bytes = if directory { 0 } else { meta.len() };
        self.plan.bytes = self
            .plan
            .bytes
            .checked_add(bytes)
            .ok_or_else(|| tr("arc-limit"))?;
        self.plan.largest = self.plan.largest.max(bytes);
        self.plan.files += u64::from(!directory);
        self.plan.entries.push(Entry {
            source: path.into(),
            name: internal.clone(),
            id,
            directory,
            bytes,
            modified: meta.modified().map_err(|e| problem(path, e))?,
            attributes: attributes(&meta),
        });
        if directory {
            let entries = fs::read_dir(path).map_err(|e| problem(path, e))?;
            let mut used = HashSet::new();
            for entry in entries {
                let child = entry.map_err(|e| problem(path, e))?.path();
                let part = valid_name(&child)?;
                let rel = if relative.is_empty() {
                    part.into()
                } else {
                    format!("{relative}/{part}")
                };
                self.visit(
                    &child,
                    &rel,
                    &format!("{internal}/"),
                    &mut used,
                    None,
                    depth + 1,
                )?;
            }
        }
        Ok(())
    }
}

// Map one-time exceptions only under roots that were matched by identity.
pub(super) fn rebase<'a>(
    include: &HashSet<PathBuf>,
    roots: impl Iterator<Item = (&'a PathBuf, &'a PathBuf)>,
) -> Result<HashSet<PathBuf>, String> {
    let roots: std::collections::HashMap<_, _> =
        roots.map(|(old, new)| (old.as_path(), new)).collect();
    include
        .iter()
        .map(|path| {
            for parent in path.ancestors() {
                if let Some(new) = roots.get(parent) {
                    if parent == path {
                        return Ok((*new).clone());
                    }
                    return Ok(new.join(path.strip_prefix(parent).unwrap()));
                }
            }
            Err(problem(path, tr("arc-changed")))
        })
        .collect()
}

pub(super) fn prepare(
    sources: &mut [Source],
    exclusions: &Exclusions,
    include: &mut HashSet<PathBuf>,
    output: &Path,
    progress: &Progress,
) -> Result<Plan, String> {
    let rules = exclusions.compile()?;
    let mut roots = Vec::new();
    let mut dirs = HashSet::new();
    let mut seen = HashSet::new();
    for source in sources {
        progress.check().map_err(|e| e.to_string())?;
        let path = source
            .resolve()
            .or_else(|| {
                if include.iter().any(|p| p.starts_with(&source.path)) {
                    return None;
                }
                fs::symlink_metadata(&source.path)
                    .ok()
                    .filter(|m| !supported(m))
                    .map(|_| source.path.clone())
            })
            .ok_or_else(|| problem(&source.path, tr("missing")))?;
        if !seen.insert(path.clone()) {
            continue;
        }
        if source.directory
            && fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && supported(&m))
        {
            dirs.insert(path.clone());
        }
        roots.push((source, path));
    }
    // Resolve the entire snapshot before changing any paths. A moved root can
    // occupy a different input's old path in the same scan.
    if !include.is_empty() && roots.iter().any(|(s, p)| s.path != *p) {
        *include = rebase(include, roots.iter().map(|(s, p)| (&s.path, p)))?;
    }
    let mut walk = Walk {
        rules,
        include,
        output,
        progress,
        plan: Plan::default(),
        budget: 32 * 1024 * 1024,
        remaining: 100_000,
    };
    let mut used = HashSet::new();
    let mut overlaps = Vec::new();
    for (source, path) in roots {
        source.path.clone_from(&path);
        if path.ancestors().skip(1).any(|p| dirs.contains(p)) {
            overlaps.push(path);
            continue;
        }
        walk.visit(&path, "", "", &mut used, Some(source), 0)?;
    }
    if !overlaps.is_empty() {
        let names: std::collections::HashMap<_, _> = walk
            .plan
            .entries
            .iter()
            .map(|e| (&e.source, &e.name))
            .collect();
        for path in overlaps {
            if let Some(name) = names.get(&path) {
                walk.plan.notices.push(Notice {
                    name: (*name).clone(),
                    path,
                    reason: tr("arc-overlap"),
                    optional: false,
                });
            }
        }
    }
    Ok(walk.plan)
}
