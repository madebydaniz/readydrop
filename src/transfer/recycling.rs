use crate::{
    i18n::tr,
    shelf::{Shelf, Source},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct Outcome {
    moved: HashMap<PathBuf, bool>,
    pub errors: Vec<String>,
}

impl Outcome {
    pub fn apply(&self, shelf: &mut Shelf) {
        shelf.items.retain(|item| {
            !self.moved.contains_key(&item.path)
                && !item
                    .path
                    .ancestors()
                    .skip(1)
                    .any(|p| self.moved.get(p) == Some(&true))
        });
    }
}

pub(crate) fn run(sources: &[Source]) -> Outcome {
    let context = trash::TrashContext::new();
    #[cfg(target_os = "macos")]
    let context = {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut native = context;
        native.set_delete_method(DeleteMethod::NsFileManager);
        native
    };
    recycle(sources, |path| {
        context.delete(path).map_err(|e| e.to_string())
    })
}

fn recycle(sources: &[Source], mut send: impl FnMut(&Path) -> Result<(), String>) -> Outcome {
    let mut result = Outcome::default();
    for source in super::top_level(sources) {
        let path = &source.path;
        let outcome = source.checked_metadata().and_then(|meta| {
            if path.file_name().is_none()
                || !path.is_absolute()
                || path
                    .components()
                    .any(|c| c == std::path::Component::ParentDir)
            {
                return Err(tr("missing"));
            }
            send(path)?;
            Ok(meta.is_dir())
        });
        match outcome {
            Ok(directory) => {
                result.moved.insert(path.clone(), directory);
            }
            Err(error) => result.errors.push(format!("{} — {error}", path.display())),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn recycling_uses_top_level_paths_and_keeps_failures_and_unselected_items() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        let child = folder.join("child");
        let denied = dir.path().join("denied");
        let other = dir.path().join("other");
        fs::create_dir(&folder).unwrap();
        for path in [&child, &denied, &other] {
            fs::write(path, "test").unwrap();
        }
        let mut shelf = Shelf::default();
        shelf.add(&[child, denied.clone(), folder.clone(), other.clone()]);
        shelf.apply_scan(shelf.scan()());
        for item in &mut shelf.items {
            item.selected = item.path != other;
        }
        let bin = dir.path().join("bin");
        let result = recycle(&shelf.batch(), |path| {
            if path == denied {
                return Err("denied".into());
            }
            assert_eq!(path, folder);
            fs::rename(path, &bin).map_err(|e| e.to_string())
        });
        result.apply(&mut shelf);
        assert!(bin.join("child").is_file());
        assert_eq!(result.errors.len(), 1);
        assert_eq!(shelf.items.len(), 2);
        assert!(
            shelf
                .items
                .iter()
                .all(|i| i.path == denied || i.path == other)
        );
        assert_eq!(shelf.batch_paths(), [(denied, false)]);
    }

    #[test]
    fn recycling_rejects_replaced_sources_before_calling_the_os() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("before");
        fs::write(&path, "original").unwrap();
        let mut shelf = Shelf::default();
        shelf.add(std::slice::from_ref(&path));
        shelf.apply_scan(shelf.scan()());
        let batch = shelf.batch();
        fs::rename(&path, dir.path().join("after")).unwrap();
        fs::write(&path, "replacement").unwrap();
        let result = recycle(&batch, |_| panic!("unexpected recycle"));
        result.apply(&mut shelf);
        assert_eq!(result.errors.len(), 1);
        assert_eq!(shelf.items.len(), 1);
        assert_eq!(fs::read_to_string(path).unwrap(), "replacement");
    }
}
