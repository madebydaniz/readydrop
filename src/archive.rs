mod plan;
pub mod ui;
mod writer;

use crate::i18n::tr;
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Zip,
    SevenZip,
}
impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZip => "7z",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Compression {
    Store,
    Fast,
    #[default]
    Balanced,
    Maximum,
}
impl Compression {
    fn level(self) -> Option<u32> {
        match self {
            Self::Store => None,
            Self::Fast => Some(1),
            Self::Balanced => Some(6),
            Self::Maximum => Some(9),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protection {
    #[default]
    Off,
    Ask,
    Saved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Rule {
    pattern: String,
    enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Exclusions {
    mac: bool,
    git: bool,
    rules: Vec<Rule>,
}
impl Default for Exclusions {
    fn default() -> Self {
        Self {
            mac: true,
            git: false,
            rules: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    format: Format,
    compression: Compression,
    protection: Protection,
    encrypt_names: bool,
    exclusions: Exclusions,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            format: Format::Zip,
            compression: Compression::Balanced,
            protection: Protection::Off,
            encrypt_names: true,
            exclusions: Exclusions::default(),
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overrides {
    format: Option<Format>,
    compression: Option<Compression>,
    protection: Option<Protection>,
    encrypt_names: Option<bool>,
    exclusions: Option<Exclusions>,
}
#[derive(Clone, Copy)]
enum Group {
    Format,
    Compression,
    Password,
    Exclusions,
}

impl Overrides {
    fn custom(&self, group: Group) -> bool {
        match group {
            Group::Format => self.format.is_some(),
            Group::Compression => self.compression.is_some(),
            Group::Password => self.protection.is_some() || self.encrypt_names.is_some(),
            Group::Exclusions => self.exclusions.is_some(),
        }
    }

    fn reset(&mut self, group: Group) {
        match group {
            Group::Format => self.format = None,
            Group::Compression => self.compression = None,
            Group::Password => {
                self.protection = None;
                self.encrypt_names = None;
            }
            Group::Exclusions => self.exclusions = None,
        }
    }

    fn from_options(v: Options) -> Self {
        Self {
            format: Some(v.format),
            compression: Some(v.compression),
            protection: Some(v.protection),
            encrypt_names: Some(v.encrypt_names),
            exclusions: Some(v.exclusions),
        }
    }
    fn apply(&self, mut base: Options) -> Options {
        if let Some(v) = self.format {
            base.format = v;
        }
        if let Some(v) = self.compression {
            base.compression = v;
        }
        if let Some(v) = self.protection {
            base.protection = v;
        }
        if let Some(v) = self.encrypt_names {
            base.encrypt_names = v;
        }
        if let Some(ref v) = self.exclusions {
            base.exclusions = v.clone();
        }
        base
    }
    fn merge(&mut self, patch: &Self) {
        self.format = patch.format.or(self.format);
        self.compression = patch.compression.or(self.compression);
        self.protection = patch.protection.or(self.protection);
        self.encrypt_names = patch.encrypt_names.or(self.encrypt_names);
        if patch.exclusions.is_some() {
            self.exclusions.clone_from(&patch.exclusions);
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Retry {
    options: Options,
    #[serde(with = "crate::history::paths::single")]
    output: PathBuf,
    // Older path-only requests cannot prove which files were selected.
    #[serde(default)]
    inputs: Vec<RetryInput>,
    #[serde(with = "crate::history::paths")]
    include: HashSet<PathBuf>,
    pub partial: writer::Partial,
}

#[derive(Clone, Serialize, Deserialize)]
struct RetryInput {
    #[serde(with = "crate::history::paths::single")]
    path: PathBuf,
    identity: crate::identity::Identity,
}

impl RetryInput {
    fn capture(source: &crate::shelf::Source) -> Result<Self, String> {
        Ok(Self {
            path: source.path.clone(),
            identity: source
                .reference
                .identity()
                .ok_or_else(|| plan::problem(&source.path, tr("missing")))?,
        })
    }
}

impl Retry {
    fn restore(
        &self,
        shelf: &crate::Shelf,
    ) -> Result<(Vec<crate::shelf::Source>, HashSet<PathBuf>), String> {
        if self.inputs.is_empty() {
            return Err(tr("arc-changed"));
        }
        let mut by_id = std::collections::HashMap::<_, Vec<_>>::new();
        for item in &shelf.items {
            if let Some(id) = item.reference.identity() {
                by_id.entry(id).or_default().push(item);
            }
        }
        let sources = self
            .inputs
            .iter()
            .map(|input| {
                let missing = || plan::problem(&input.path, tr("missing"));
                let candidates = by_id.get_mut(&input.identity).ok_or_else(missing)?;
                let index = candidates
                    .iter()
                    .position(|i| i.path == input.path)
                    .or_else(|| (candidates.len() == 1).then_some(0))
                    .ok_or_else(missing)?;
                Ok(candidates.swap_remove(index).source())
            })
            .collect::<Result<Vec<_>, String>>()?;
        let include = plan::rebase(
            &self.include,
            self.inputs
                .iter()
                .zip(&sources)
                .map(|(old, new)| (&old.path, &new.path)),
        )?;
        Ok((sources, include))
    }
}

pub struct Defaults {
    path: PathBuf,
    options: Options,
    error: Option<String>,
}
impl Global for Defaults {}
impl Defaults {
    fn load(path: PathBuf) -> Self {
        let loaded = match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Options::default()),
            Err(e) => Err(e),
        };
        match loaded {
            Ok(options) => Self {
                path,
                options,
                error: None,
            },
            Err(e) => Self {
                path,
                options: Options::default(),
                error: Some(e.to_string()),
            },
        }
    }
    fn save(&mut self, options: Options) -> io::Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(
            self.path.parent().ok_or(io::ErrorKind::InvalidInput)?,
        )?;
        temp.write_all(&serde_json::to_vec_pretty(&options)?)?;
        temp.as_file_mut().sync_all()?;
        temp.persist(&self.path)?;
        self.options = options;
        self.error = None;
        Ok(())
    }
}

pub fn install(cx: &mut App, path: PathBuf) {
    cx.set_global(Defaults::load(path));
}

// Keep separators and numeric extensions in path order next to RTL names.
fn display_path(path: &std::path::Path) -> String {
    let path = path.to_string_lossy();
    if path.is_ascii() {
        return path.into_owned();
    }
    let mut display = String::from("\u{200e}");
    for ch in path.chars() {
        if matches!(ch, '/' | '\\' | '.') {
            display.push('\u{200e}');
        }
        display.push(ch);
    }
    display
}

type Secret = Zeroizing<String>;

fn confirmed(value: &str, confirmation: &str) -> Result<Secret, String> {
    if value.is_empty() || value.contains('\0') {
        return Err(tr("arc-empty-password"));
    }
    if value != confirmation {
        return Err(tr("arc-mismatch"));
    }
    Ok(Zeroizing::new(value.to_owned()))
}

fn storage_error(err: keyring::Error) -> String {
    tr(match err {
        keyring::Error::NoEntry => "arc-no-secret",
        keyring::Error::NoStorageAccess(_) => "arc-locked",
        _ => "arc-storage",
    })
}
fn credential() -> Result<keyring::Entry, String> {
    keyring::Entry::new("com.madebydaniz.readydrop.archives", "default").map_err(storage_error)
}
fn resolve_password(
    policy: Protection,
    supplied: Option<Secret>,
    saved: impl FnOnce() -> Result<String, keyring::Error>,
) -> Result<Option<Secret>, String> {
    let password = match policy {
        Protection::Off => return Ok(None),
        Protection::Ask => supplied.ok_or_else(|| tr("arc-empty-password"))?,
        Protection::Saved => Zeroizing::new(saved().map_err(storage_error)?),
    };
    if password.is_empty() || password.contains('\0') {
        return Err(tr("arc-empty-password"));
    }
    Ok(Some(password))
}

#[derive(Clone, Default)]
pub struct Progress {
    cancel: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
    files: Arc<AtomicU64>,
}
impl Progress {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err(io::Error::other(tr("arc-cancelled")))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
