use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::HashSet,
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
        return format!("{bytes} B");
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
    format!("{bytes} B")
}

#[derive(Debug)]
pub struct Item {
    pub path: PathBuf,
    pub directory: bool,
    pub selected: bool,
    pub bytes: Option<u64>,
    added: usize,
}

impl Item {
    fn group(&self) -> &'static str {
        if self.directory {
            "folders"
        } else {
            file_group(&self.path)
        }
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

fn file_group(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "heic" | "heif" | "avif" | "tif"
        | "tiff" | "svg" | "dng" => "images",
        "pdf" => "pdfs",
        "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" => "videos",
        "mp3" | "m4a" | "wav" | "ogg" | "aac" | "flac" | "aiff" => "audio",
        "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "pages" => "documents",
        "csv" | "xls" | "xlsx" | "ods" | "numbers" => "spreadsheets",
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" => "archives",
        _ => "files",
    }
}

pub fn single_file_title(path: &Path) -> String {
    suggested_title(path.parent(), file_group(path))
}

fn suggested_title(parent: Option<&Path>, kind: &str) -> String {
    if let Some(folder) = parent.and_then(Path::file_name) {
        crate::i18n::shelf_title(&folder.to_string_lossy(), kind)
    } else {
        crate::i18n::tr(kind)
    }
}

#[derive(Default)]
pub struct Shelf {
    pub items: Vec<Item>,
    pub sort: Sort,
    next_id: usize,
}

impl Shelf {
    pub fn add(&mut self, paths: &[PathBuf]) -> usize {
        let mut seen: HashSet<&Path> = self.items.iter().map(|item| item.path.as_path()).collect();
        let mut skipped = 0;
        let mut added = Vec::new();
        for path in paths {
            if !seen.insert(path) {
                continue;
            }
            match fs::metadata(path) {
                Ok(metadata) if path.is_absolute() && (metadata.is_file() || metadata.is_dir()) => {
                    added.push(Item {
                        path: path.clone(),
                        directory: metadata.is_dir(),
                        selected: false,
                        bytes: metadata.is_file().then_some(metadata.len()),
                        added: self.next_id,
                    });
                    self.next_id += 1;
                }
                _ => skipped += 1,
            }
        }
        if !added.is_empty() {
            self.items.extend(added);
            if self.sort != Sort::Added {
                self.sort_by(self.sort);
            }
        }
        skipped
    }

    pub fn default_name(&self) -> String {
        let first = match self.items.as_slice() {
            [] => return "ReadyDrop".into(),
            [only] if !only.directory => return single_file_title(&only.path),
            [first, ..] => first,
        };
        let group = first.group();
        let kind = if self.items.iter().all(|item| item.group() == group) {
            group
        } else if self.items.iter().any(|item| item.directory) {
            "items"
        } else {
            "files"
        };

        let parent = first.path.parent().filter(|parent| {
            self.items
                .iter()
                .all(|item| item.path.parent() == Some(*parent))
        });
        suggested_title(parent, kind)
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

    pub fn selection_count(&self) -> usize {
        self.items.iter().filter(|item| item.selected).count()
    }

    pub fn remove_selection(&mut self) {
        self.items.retain(|item| !item.selected);
    }

    pub fn paths_in_added_order(&self) -> Vec<PathBuf> {
        let mut items: Vec<_> = self.items.iter().collect();
        items.sort_unstable_by_key(|item| item.added);
        items.into_iter().map(|item| item.path.clone()).collect()
    }

    pub fn batch(&self) -> Vec<(PathBuf, bool)> {
        let all = !self.items.iter().any(|item| item.selected);
        self.items
            .iter()
            .filter(|item| all || item.selected)
            .map(|item| (item.path.clone(), item.directory))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(shelf.add(std::slice::from_ref(&first)), 0);
        assert_eq!(
            shelf.add(&[
                second.clone(),
                first.clone(),
                folder.clone(),
                folder.clone()
            ]),
            0
        );
        assert_eq!(
            shelf.batch(),
            [
                (first.clone(), false),
                (second.clone(), false),
                (folder.clone(), true)
            ]
        );

        shelf.items[0].selected = true;
        shelf.items[2].selected = true;
        assert_eq!(
            shelf.batch(),
            [(first.clone(), false), (folder.clone(), true)]
        );
        shelf.remove_selection();
        assert_eq!(shelf.batch(), [(second.clone(), false)]);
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
        shelf.add(&paths[..3]);
        shelf.items[1].selected = true;
        let names = |s: &Shelf| s.items.iter().map(Item::name).collect::<Vec<_>>();
        shelf.sort_by(Sort::Name);
        assert_eq!(names(&shelf), ["a.txt", "Beta.txt", "z.png"]);
        shelf.sort_by(Sort::NameDescending);
        assert_eq!(names(&shelf), ["z.png", "Beta.txt", "a.txt"]);
        shelf.sort_by(Sort::Kind);
        assert_eq!(names(&shelf), ["z.png", "a.txt", "Beta.txt"]);
        shelf.sort_by(Sort::Largest);
        shelf.add(&paths[3..]);
        assert_eq!(names(&shelf), ["Other.png", "a.txt", "Beta.txt", "z.png"]);
        assert_eq!(shelf.total_size(), Some(10));
        assert_eq!(shelf.batch(), [(paths[1].clone(), false)]);
        shelf.remove_selection();
        shelf.sort_by(Sort::Added);
        assert_eq!(names(&shelf), ["z.png", "a.txt", "Other.png"]);
        assert_eq!(file_size(481_123), "481 KB");
        shelf.add(&[dir.path().to_owned()]);
        assert_eq!(shelf.total_size(), None);
    }

    #[test]
    fn default_names_use_the_shared_source_and_type_without_depending_on_sort() {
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
        shelf.add(&paths[..1]);
        assert_eq!(shelf.default_name(), "Desktop Images");
        shelf.add(&paths[1..2]);
        shelf.sort_by(Sort::Name);
        assert_eq!(shelf.default_name(), "Desktop Images");
        shelf.add(&paths[2..3]);
        assert_eq!(shelf.default_name(), "Images");
        shelf.add(&paths[3..]);
        assert_eq!(shelf.default_name(), "Files");
        shelf.add(&[desktop]);
        assert_eq!(shelf.default_name(), "Items");
    }

    #[test]
    fn skips_missing_paths_without_losing_valid_items() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_owned();
        let mut shelf = Shelf::default();
        assert_eq!(shelf.add(&[path.join("missing"), path.clone()]), 1);
        assert_eq!(shelf.batch(), [(path, true)]);
    }
}
