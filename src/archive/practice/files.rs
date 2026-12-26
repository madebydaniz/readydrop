use super::super::{
    Options, Progress, plan,
    ui::output_path,
    writer::{Job, Staging},
};
use crate::{Shelf, i18n::tr, identity::Identity, shelf::Source};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) const DEMO: &str = "ReadyDrop Demo";
pub(super) const SAMPLES: [(&str, &[u8]); 2] = [
    (
        "Plan.txt",
        include_bytes!("../../../assets/practice/Plan.txt"),
    ),
    (
        "یادداشت.txt",
        include_bytes!("../../../assets/practice/یادداشت.txt"),
    ),
];

struct Owned {
    path: PathBuf,
    id: Identity,
}

impl Owned {
    fn directory(path: PathBuf) -> io::Result<Self> {
        let (id, meta) = Identity::at(&path)?;
        if !meta.is_dir() || !plan::supported(&meta) {
            return Err(io::Error::other(tr("arc-changed")));
        }
        Ok(Self { path, id })
    }
    fn intact(&self) -> bool {
        Identity::at(&self.path).is_ok_and(|(id, meta)| id == self.id && plan::supported(&meta))
    }
    fn matches(&self, bytes: &[u8]) -> bool {
        if !self.intact() {
            return false;
        }
        let Ok(file) = File::open(&self.path) else {
            return false;
        };
        let mut actual = Vec::new();
        Identity::of(&file).is_ok_and(|id| id == self.id)
            && file
                .take(bytes.len() as u64 + 1)
                .read_to_end(&mut actual)
                .is_ok()
            && actual == bytes
            && self.intact()
    }
}

pub(super) struct Samples {
    root: Owned,
    folder: Owned,
    files: Vec<Owned>,
}

impl Samples {
    pub fn create() -> io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("readydrop-practice-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        // Never let TempDir recursively delete unexpected or replaced contents.
        let root = Owned::directory(builder.tempdir()?.keep().canonicalize()?)?;
        let path = root.path.join(DEMO);
        fs::create_dir(&path)?;
        let folder = Owned::directory(path)?;
        let mut samples = Self {
            root,
            folder,
            files: Vec::new(),
        };
        for (name, bytes) in SAMPLES {
            let path = samples.folder.path.join(name);
            let mut file = File::create_new(&path)?;
            samples.files.push(Owned {
                path,
                id: Identity::of(&file)?,
            });
            file.write_all(bytes)?;
        }
        Ok(samples)
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }
    fn owned(&self) -> bool {
        self.root.intact() && self.folder.intact()
    }

    pub fn archive(
        &self,
        mut sources: Vec<Source>,
        folder: &Path,
        progress: Progress,
    ) -> Result<Shelf, String> {
        let options = Options::default();
        let folder = folder.canonicalize().map_err(|e| e.to_string())?;
        let output = output_path(&folder, DEMO, &options).ok_or_else(|| tr("arc-invalid-name"))?;
        if folder.starts_with(&self.root.path) || !folder.is_dir() {
            return Err(tr("arc-invalid-name"));
        }
        if output.symlink_metadata().is_ok() {
            return Err(tr("tour-exists"));
        }
        if !self.owned()
            || !self
                .files
                .iter()
                .zip(SAMPLES)
                .all(|(f, (_, bytes))| f.matches(bytes))
        {
            return Err(tr("arc-changed"));
        }
        let plan = plan::prepare(
            &mut sources,
            &options.exclusions,
            &mut Default::default(),
            &output,
            &progress,
        )?;
        plan.validate(&options)?;
        if !self.owned()
            || plan.entries.len() != SAMPLES.len()
            || !self.files.iter().zip(SAMPLES).all(|(f, (name, _))| {
                plan.entries
                    .iter()
                    .any(|e| e.source == f.path && e.id == f.id && e.name == name)
            })
        {
            return Err(tr("arc-changed"));
        }
        let stage = Staging::new(&output).map_err(|e| e.to_string())?;
        let id = stage.partial.id.clone();
        let size = Job {
            plan: Arc::new(plan),
            options,
            output: output.clone(),
            progress,
            secret: None,
        }
        .run_guarded(stage)?;
        let mut result = Shelf::default();
        let paths = [output];
        result.add_results(&paths, &paths);
        let Some(item) = result.items.first() else {
            return Err(tr("tour-missing"));
        };
        if !item.available()
            || item.bytes != Some(size)
            || item.source().reference.identity() != Some(id)
        {
            return Err(tr("tour-missing"));
        }
        Ok(result)
    }
}

impl Drop for Samples {
    fn drop(&mut self) {
        for (file, (_, bytes)) in self.files.iter().zip(SAMPLES) {
            if self.owned() && file.matches(bytes) {
                let _ = fs::remove_file(&file.path);
            }
        }
        if self.owned() {
            let _ = fs::remove_dir(&self.folder.path);
        }
        if self.root.intact() {
            let _ = fs::remove_dir(&self.root.path);
        }
    }
}
