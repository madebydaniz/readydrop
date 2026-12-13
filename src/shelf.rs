use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Item {
    pub path: PathBuf,
    pub directory: bool,
    pub selected: bool,
}

impl Item {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

#[derive(Default)]
pub struct Shelf {
    pub items: Vec<Item>,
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
                    });
                }
                _ => skipped += 1,
            }
        }
        self.items.extend(added);
        skipped
    }

    pub fn selection_count(&self) -> usize {
        self.items.iter().filter(|item| item.selected).count()
    }

    pub fn remove_selection(&mut self) {
        self.items.retain(|item| !item.selected);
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
    fn skips_missing_paths_without_losing_valid_items() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_owned();
        let mut shelf = Shelf::default();
        assert_eq!(shelf.add(&[path.join("missing"), path.clone()]), 1);
        assert_eq!(shelf.batch(), [(path, true)]);
    }
}
