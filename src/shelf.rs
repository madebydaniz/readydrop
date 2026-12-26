pub(crate) mod window;
use crate::flow::MediaKind;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Added,
    Name,
    NameDescending,
    Kind,
    Largest,
}

impl Sort {
    pub const OPTIONS: [(Self, &'static str); 5] = [
        (Self::Added, "date-added"),
        (Self::Name, "name-az"),
        (Self::NameDescending, "name-za"),
        (Self::Kind, "kind"),
        (Self::Largest, "largest"),
    ];
}

pub fn file_size(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{} KB", bytes as f64 / 1000.);
    }
    let mut value = bytes as f64;
    for unit in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        value /= 1000.;
        if value < 999.5 {
            return if value < 10. {
                format!("{value:.1} {unit}")
            } else {
                format!("{value:.0} {unit}")
            };
        }
    }
    format!("{value:.0} EB")
}

pub fn file_size_change(before: u64, after: u64) -> String {
    format!("{} → {}", file_size(before), file_size(after))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Availability {
    Checking,
    Available,
    Unavailable,
}

#[derive(Debug)]
pub struct Item {
    pub content: crate::content::Kind,
    pub path: PathBuf,
    pub reference: crate::identity::Reference,
    pub directory: bool,
    pub selected: bool,
    // A withdrawn result remains available for an explicit user selection.
    pub(crate) withdrawn: bool,
    pub availability: Availability,
    pub bytes: Option<u64>,
    caption: Option<String>,
    media: Option<MediaHint>,
    added: usize,
}

#[derive(Clone)]
pub struct Source {
    pub content: crate::content::Kind,
    pub path: PathBuf,
    pub directory: bool,
    pub reference: crate::identity::Reference,
}

pub(crate) fn source_count(sources: &[Source]) -> String {
    crate::i18n::counted(
        if sources.iter().any(|s| s.directory || s.content.managed()) {
            "item-count"
        } else {
            "file-count"
        },
        sources.len(),
    )
}

impl Source {
    pub fn checked_metadata(&self) -> Result<fs::Metadata, String> {
        let (id, meta) = crate::identity::Identity::at(&self.path).map_err(|e| e.to_string())?;
        if self.reference.identity().as_ref() != Some(&id) {
            return Err(crate::i18n::tr("transfer-changed"));
        }
        Ok(meta)
    }

    pub fn resolve(&self) -> Option<PathBuf> {
        let (path, meta) = self.reference.scan(self.path.clone())?;
        (if self.directory {
            meta.is_dir()
        } else {
            meta.is_file()
        })
        .then_some(path)
    }
}

impl Item {
    pub(crate) fn redaction_pdf(&self) -> bool {
        self.media.and_then(|m| m.kind) == Some(crate::flow::MediaKind::Pdf)
            || self
                .path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
    }

    pub(crate) fn redactable(&self) -> bool {
        !self.directory
            && self.content != crate::content::Kind::Link
            && (crate::flow::redact::text_source(&self.path)
                || self.redaction_pdf()
                || self.media.and_then(|m| m.kind) == Some(crate::flow::MediaKind::Image)
                || (self.media.is_none()
                    && self
                        .path
                        .extension()
                        .and_then(|v| v.to_str())
                        .is_some_and(|s| {
                            matches!(
                                s.to_ascii_lowercase().as_str(),
                                "png" | "jpg" | "jpeg" | "webp"
                            )
                        })))
    }

    pub fn source(&self) -> Source {
        Source {
            content: self.content,
            path: self.path.clone(),
            directory: self.directory,
            reference: self.reference.clone(),
        }
    }

    pub fn available(&self) -> bool {
        self.availability == Availability::Available
    }

    pub fn label(&self) -> String {
        if self.content.textual()
            && let Some(text) = &self.caption
        {
            return text.clone();
        }
        self.name()
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

// Cache the signature only. The Flow scan still verifies the entire input.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MediaHint {
    modified: Option<std::time::SystemTime>,
    kind: Option<MediaKind>,
}

impl MediaHint {
    fn read(path: &Path, meta: &fs::Metadata, cached: Option<Self>) -> Option<Self> {
        use std::io::Read;
        let modified = meta.modified().ok();
        if modified.is_some() && cached.is_some_and(|c| c.modified == modified) {
            return cached;
        }
        let mut bytes = [0; 16];
        let n = fs::File::open(path).ok()?.read(&mut bytes).ok()?;
        Some(Self {
            modified,
            kind: MediaKind::sniff(&bytes[..n]),
        })
    }
}

pub(crate) struct Scanned {
    media: Option<MediaHint>,
    path: PathBuf,
    meta: fs::Metadata,
    caption: Option<String>,
}

fn caption(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = [0; 512];
    let len = fs::File::open(path).ok()?.read(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes[..len]);
    Some(text.trim().lines().next()?.chars().take(100).collect())
}

type Scan = HashMap<usize, Option<Scanned>>;

#[derive(Default)]
pub struct Shelf {
    pub items: Vec<Item>,
    pub sort: Sort,
    next_id: usize,
    cleared: bool,
    store: Option<crate::content::Store>,
}

impl Shelf {
    fn with_store(cx: &gpui::App) -> Self {
        Self {
            store: cx.try_global::<crate::content::Store>().cloned(),
            ..Default::default()
        }
    }

    pub(crate) fn add_results(&mut self, paths: &[PathBuf], selected: &[PathBuf]) {
        self.add(paths);
        self.cleared = selected.is_empty();
        for item in &mut self.items {
            item.selected = selected.contains(&item.path);
            if paths.contains(&item.path) {
                item.reference.remember(&item.path);
                if let Ok(meta) = item.source().checked_metadata() {
                    item.withdrawn = false;
                    item.bytes = Some(meta.len());
                    item.availability = crate::shelf::Availability::Available;
                }
            }
        }
        self.sort_by(self.sort);
    }

    pub fn add(&mut self, paths: &[PathBuf]) -> usize {
        let mut seen: HashSet<&Path> = self.items.iter().map(|item| item.path.as_path()).collect();
        let mut skipped = 0;
        let mut added = Vec::new();
        for path in paths {
            if !seen.insert(path) {
                continue;
            }
            if !path.is_absolute() {
                skipped += 1;
                continue;
            }
            added.push(Item {
                content: self
                    .store
                    .as_ref()
                    .map(|s| s.kind(path))
                    .unwrap_or_default(),
                path: path.clone(),
                reference: Default::default(),
                directory: false,
                selected: false,
                withdrawn: false,
                availability: Availability::Checking,
                bytes: None,
                caption: None,
                media: None,
                added: self.next_id,
            });
            self.next_id += 1;
        }
        if !added.is_empty() {
            self.items.extend(added);
            if self.sort != Sort::Added {
                self.sort_by(self.sort);
            }
        }
        skipped
    }

    pub fn scan(&self) -> impl FnOnce() -> Scan + Send + use<> {
        let paths: Vec<_> = self
            .items
            .iter()
            .map(|i| {
                let id = i.added;
                let path = i.path.clone();
                let reference = i.reference.clone();
                let textual = i.content.textual();
                let needs_caption = textual && i.caption.is_none();
                let cached = i.media;
                let bytes = i.bytes;
                move || {
                    let result = reference
                        .scan(path.clone())
                        .filter(|(_, meta)| meta.is_file() || meta.is_dir())
                        .map(|(resolved, meta)| Scanned {
                            media: if meta.is_file() && !textual {
                                let previous = cached
                                    .filter(|_| resolved == path && bytes == Some(meta.len()));
                                MediaHint::read(&resolved, &meta, previous)
                            } else {
                                None
                            },
                            caption: if needs_caption {
                                caption(&resolved)
                            } else {
                                None
                            },
                            path: resolved,
                            meta,
                        });
                    (id, result)
                }
            })
            .collect();
        move || paths.into_iter().map(|scan| scan()).collect()
    }

    pub fn apply_scan(&mut self, mut results: Scan) -> bool {
        let mut changed = false;
        let mut moved = false;
        for item in &mut self.items {
            let Some(result) = results.remove(&item.added) else {
                continue;
            };
            let old = (item.availability, item.directory, item.bytes, item.media);
            if let Some(Scanned {
                media,
                path,
                meta,
                caption,
            }) = result
            {
                item.media = media;
                if caption.is_some() {
                    item.caption = caption;
                }
                if item.path != path {
                    item.content = self
                        .store
                        .as_ref()
                        .map(|s| s.kind(&path))
                        .unwrap_or_default();
                    item.path = path;
                    moved = true;
                }
                item.availability = Availability::Available;
                item.directory = meta.is_dir();
                item.bytes = meta.is_file().then_some(meta.len());
            } else {
                item.media = None;
                item.availability = Availability::Unavailable;
                item.bytes = None;
            }
            changed |= old != (item.availability, item.directory, item.bytes, item.media);
        }
        if moved {
            // The same file can be dropped at its new location before the next scan.
            let selected: HashSet<_> = self
                .items
                .iter()
                .filter(|item| item.available() && item.selected)
                .map(|item| item.path.clone())
                .collect();
            let mut seen = HashSet::new();
            self.items.retain_mut(|item| {
                if !item.available() {
                    return true;
                }
                item.selected = selected.contains(&item.path);
                seen.insert(item.path.clone())
            });
        }
        if (moved && self.sort != Sort::Added)
            || (changed && matches!(self.sort, Sort::Kind | Sort::Largest))
        {
            self.sort_by(self.sort);
        }
        changed || moved
    }

    pub fn default_name(&self) -> String {
        if self.items.is_empty() {
            return "ReadyDrop".into();
        }
        let key = if self
            .items
            .iter()
            .any(|item| item.directory || item.content.managed())
        {
            "item-count"
        } else {
            "file-count"
        };
        crate::i18n::counted(key, self.items.len())
    }

    pub fn sort_by(&mut self, sort: Sort) {
        self.sort = sort;
        let name = |item: &Item| item.name().to_lowercase();
        match sort {
            Sort::Added => self.items.sort_by_key(|item| item.added),
            Sort::Name => self
                .items
                .sort_by_cached_key(|item| (name(item), item.added)),
            Sort::NameDescending => self
                .items
                .sort_by_cached_key(|item| (Reverse(name(item)), item.added)),
            Sort::Kind => self.items.sort_by_cached_key(|item| {
                let kind = (!item.directory).then(|| {
                    item.path
                        .extension()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase()
                });
                (kind, name(item), item.added)
            }),
            Sort::Largest => self
                .items
                .sort_by_key(|item| (Reverse(item.bytes), item.added)),
        }
    }

    pub fn total_size(&self) -> Option<u64> {
        self.items
            .iter()
            .try_fold(0_u64, |sum, item| sum.checked_add(item.bytes?))
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.cleared || self.items.iter().any(|i| i.selected)
    }

    pub(crate) fn set_selection(&mut self, all: bool) {
        for item in &mut self.items {
            item.selected = all && item.available();
        }
        self.cleared = !all;
    }

    pub fn selection_count(&self) -> usize {
        self.items.iter().filter(|item| item.selected).count()
    }

    pub fn remove_selection(&mut self) {
        self.items.retain(|item| !item.selected);
    }

    pub fn in_added_order(&self) -> Vec<&Item> {
        let mut items: Vec<_> = self.items.iter().collect();
        items.sort_unstable_by_key(|item| item.added);
        items
    }

    #[cfg(test)]
    pub fn batch_paths(&self) -> Vec<(PathBuf, bool)> {
        self.batch()
            .into_iter()
            .map(|s| (s.path, s.directory))
            .collect()
    }

    pub fn available_files(&self) -> impl Iterator<Item = &Item> {
        self.batch_items()
            .filter(|item| !item.directory && item.content != crate::content::Kind::Image)
    }

    pub(crate) fn drag_items(&self) -> impl Iterator<Item = &Item> {
        let explicit = self.has_selection();
        self.items.iter().filter(move |item| {
            if explicit {
                item.selected
            } else {
                item.available() && !item.withdrawn
            }
        })
    }

    pub fn batch_items(&self) -> impl Iterator<Item = &Item> {
        self.drag_items().filter(|item| item.available())
    }

    pub fn batch(&self) -> Vec<Source> {
        self.batch_items().map(Item::source).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(shelf: &mut Shelf, paths: &[PathBuf]) -> usize {
        let skipped = shelf.add(paths);
        shelf.apply_scan(shelf.scan()());
        skipped
    }

    #[test]
    fn withdrawn_products_require_explicit_selection_without_blocking_ordinary_items() {
        let d = tempfile::tempdir().unwrap();
        let paths = ["result", "notes"].map(|name| d.path().join(name));
        for path in &paths {
            fs::write(path, "fixture").unwrap();
        }
        let mut shelf = Shelf::default();
        add(&mut shelf, &paths);
        let drag = crate::transfer::Batch::for_drag;
        assert_eq!(drag(&shelf).len(), 2);
        shelf.items[0].withdrawn = true;
        assert_eq!(shelf.batch_paths(), vec![(paths[1].clone(), false)]);
        assert!(!drag(&shelf).contains(&paths[0]));
        assert!(drag(&shelf).contains(&paths[1]));
        shelf.items[0].selected = true;
        assert_eq!(shelf.batch_paths(), vec![(paths[0].clone(), false)]);
        assert!(drag(&shelf).contains(&paths[0]));
        shelf.set_selection(false);
        assert_eq!(drag(&shelf).len(), 0);
        shelf.cleared = false;
        assert!(!drag(&shelf).contains(&paths[0]));
    }

    #[test]
    fn combines_drops_in_order_by_path_and_keeps_folders_intact() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let first = a.path().join("notes.txt");
        let second = b.path().join("notes.txt");
        let folder = b.path().join("Photo album");
        fs::write(&first, "one").unwrap();
        fs::write(&second, "two").unwrap();
        fs::create_dir(&folder).unwrap();

        let mut shelf = Shelf::default();
        assert_eq!(add(&mut shelf, std::slice::from_ref(&first)), 0);
        assert_eq!(
            add(
                &mut shelf,
                &[
                    second.clone(),
                    first.clone(),
                    folder.clone(),
                    folder.clone()
                ]
            ),
            0
        );
        assert_eq!(
            shelf.batch_paths(),
            [
                (first.clone(), false),
                (second.clone(), false),
                (folder.clone(), true)
            ]
        );

        shelf.items[0].selected = true;
        shelf.items[2].selected = true;
        assert_eq!(
            shelf.batch_paths(),
            [(first.clone(), false), (folder.clone(), true)]
        );
        shelf.remove_selection();
        assert_eq!(shelf.batch_paths(), [(second.clone(), false)]);
        assert_eq!(fs::read_to_string(first).unwrap(), "one");
        assert_eq!(fs::read_to_string(second).unwrap(), "two");
        assert!(folder.is_dir());
    }

    #[test]
    fn sorting_keeps_selection_and_restores_drop_order_after_edits() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["z.png", "Beta.txt", "a.txt", "Other.png"].map(|name| dir.path().join(name));
        for (i, path) in paths.iter().enumerate() {
            fs::write(path, vec![0; i + 1]).unwrap();
        }
        let mut shelf = Shelf::default();
        add(&mut shelf, &paths[..3]);
        shelf.items[1].selected = true;
        let names = |s: &Shelf| s.items.iter().map(Item::name).collect::<Vec<_>>();
        shelf.sort_by(Sort::Name);
        assert_eq!(names(&shelf), ["a.txt", "Beta.txt", "z.png"]);
        shelf.sort_by(Sort::NameDescending);
        assert_eq!(names(&shelf), ["z.png", "Beta.txt", "a.txt"]);
        shelf.sort_by(Sort::Kind);
        assert_eq!(names(&shelf), ["z.png", "a.txt", "Beta.txt"]);
        shelf.sort_by(Sort::Largest);
        add(&mut shelf, &paths[3..]);
        assert_eq!(names(&shelf), ["Other.png", "a.txt", "Beta.txt", "z.png"]);
        assert_eq!(shelf.total_size(), Some(10));
        assert_eq!(shelf.batch_paths(), [(paths[1].clone(), false)]);
        shelf.remove_selection();
        shelf.sort_by(Sort::Added);
        assert_eq!(names(&shelf), ["z.png", "a.txt", "Other.png"]);
        assert_eq!(file_size(481_123), "481 KB");
        add(&mut shelf, &[dir.path().to_owned()]);
        assert_eq!(shelf.total_size(), None);
    }

    #[test]
    fn human_readable_file_sizes_use_decimal_units() {
        assert_eq!(file_size(0), "0 KB");
        assert_eq!(file_size(1), "0.001 KB");
        assert_eq!(file_size(118), "0.118 KB");
        assert_eq!(file_size(22_856), "23 KB");
        assert_eq!(file_size(43_509), "44 KB");
        assert_eq!(file_size(999_999), "1.0 MB");
        assert_eq!(file_size(2_500_000), "2.5 MB");
        assert_eq!(file_size(3_200_000_000), "3.2 GB");
        assert_eq!(file_size(u64::MAX), "18 EB");
        assert_eq!(file_size_change(1_500_000, 850_000), "1.5 MB → 850 KB");
    }

    #[test]
    fn count_titles_use_items_for_folders_and_files_otherwise() {
        let dir = tempfile::tempdir().unwrap();
        let desktop = dir.path().join("Desktop");
        let other = dir.path().join("Backup/Desktop");
        fs::create_dir(&desktop).unwrap();
        fs::create_dir_all(&other).unwrap();
        let paths = [
            desktop.join("z.PNG"),
            desktop.join("a.jpg"),
            other.join("b.heic"),
            other.join("notes.txt"),
        ];
        for path in &paths {
            fs::write(path, []).unwrap();
        }
        let mut shelf = Shelf::default();
        assert_eq!(shelf.default_name(), "ReadyDrop");
        add(&mut shelf, &paths[..1]);
        assert_eq!(shelf.default_name(), "1 file");
        add(&mut shelf, &paths[1..2]);
        shelf.sort_by(Sort::Name);
        assert_eq!(shelf.default_name(), "2 files");
        add(&mut shelf, &paths[2..3]);
        assert_eq!(shelf.default_name(), "3 files");
        add(&mut shelf, &paths[3..]);
        assert_eq!(shelf.default_name(), "4 files");
        add(&mut shelf, &[desktop]);
        assert_eq!(shelf.default_name(), "5 items");
    }

    #[test]
    fn missing_items_stay_selectable_and_recover_without_a_new_drop() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_owned();
        let mut shelf = Shelf::default();
        let missing = path.join("missing");
        assert_eq!(add(&mut shelf, &[missing.clone(), path.clone()]), 0);
        assert_eq!(shelf.items.len(), 2);
        assert_eq!(shelf.batch_paths(), [(path, true)]);
        shelf.items[0].selected = true;
        assert!(shelf.batch_paths().is_empty());
        fs::write(&missing, "test").unwrap();
        assert!(shelf.apply_scan(shelf.scan()()));
        assert_eq!(shelf.batch_paths(), [(missing, false)]);
        assert_eq!(shelf.items[0].bytes, Some(4));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn dropping_a_moved_file_before_rescan_keeps_one_selected_item() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("before");
        let new = dir.path().join("after");
        fs::write(&old, "fixture").unwrap();
        let mut shelf = Shelf::default();
        add(&mut shelf, std::slice::from_ref(&old));
        fs::rename(old, &new).unwrap();
        let new = new.canonicalize().unwrap();
        shelf.add(std::slice::from_ref(&new));
        shelf.items[1].selected = true;
        assert!(shelf.apply_scan(shelf.scan()()));
        assert_eq!(shelf.items.len(), 1);
        assert!(shelf.items[0].selected);
        assert_eq!(shelf.batch_paths(), [(new, false)]);
    }

    #[test]
    fn old_scan_cannot_apply_to_a_replacement_item() {
        let dir = tempfile::tempdir().unwrap();
        let mut shelf = Shelf::default();
        shelf.add(&[dir.path().to_owned()]);
        let stale = shelf.scan()();
        shelf.items.clear();
        shelf.add(&[dir.path().join("different")]);
        assert!(!shelf.apply_scan(stale));
        assert!(shelf.batch_paths().is_empty());
    }
}
