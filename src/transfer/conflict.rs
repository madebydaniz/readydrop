use crate::ShelfWindow;
use crate::platform::rename_new;
use crate::{i18n::tr, identity::Identity};
use gpui::{AsyncWindowContext, PromptButton, PromptLevel, WeakEntity};
use std::{
    collections::{HashMap, hash_map::Entry},
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Choice {
    Skip,
    Replace,
    KeepBoth,
}

pub(super) struct Answer {
    pub choice: Choice,
    pub apply_all: bool,
}

pub(super) type Requests = async_channel::Sender<(Question, async_channel::Sender<Answer>)>;

struct Target {
    snapshot: Option<Conflict>,
    pending: usize,
}

// One instance per Copy To or Move To command, owned by its background worker.
pub(super) struct Decisions {
    requests: Requests,
    targets: HashMap<PathBuf, Target>,
    remaining: usize,
    repeat: Option<Choice>,
    folders_confirmed: bool,
}

impl Decisions {
    pub fn new(requests: Requests) -> Self {
        Self {
            requests,
            targets: HashMap::new(),
            remaining: 0,
            repeat: None,
            folders_confirmed: false,
        }
    }

    pub fn register(&mut self, dest: &Path) -> io::Result<bool> {
        let target = match self.targets.entry(dest.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(Target {
                snapshot: Conflict::at(dest)?,
                pending: 0,
            }),
        };
        let expected = target.pending > 0 || target.snapshot.is_some();
        target.pending += 1;
        self.remaining += usize::from(expected);
        Ok(expected)
    }

    pub fn begin(&mut self, dest: &Path, expected: bool) {
        self.remaining -= usize::from(expected);
        if let Some(target) = self.targets.get_mut(dest) {
            target.pending -= 1;
        }
    }

    pub fn published(&mut self, dest: &Path) {
        // Another source in this transfer can have the very same output name.
        if let Some(target) = self.targets.get_mut(dest)
            && target.pending > 0
        {
            target.snapshot = Conflict::at(dest).ok().flatten();
        }
    }

    pub fn closed(&self) -> bool {
        self.requests.is_closed()
    }

    pub async fn choose(
        &mut self,
        conflict: &Conflict,
        source: &Path,
        dest: &Path,
    ) -> io::Result<Choice> {
        // A file replacement must not extend to an unconfirmed folder, a changed
        // target, the source itself or one of its ancestors.
        match self.repeat {
            Some(choice @ (Choice::Skip | Choice::KeepBoth)) => return Ok(choice),
            Some(Choice::Replace)
                if (!conflict.directory || self.folders_confirmed)
                    && self.targets.get(dest).and_then(|t| t.snapshot.as_ref())
                        == Some(conflict)
                    && !conflict.contains(source)? =>
            {
                return Ok(Choice::Replace);
            }
            _ => {}
        }
        let mut question = conflict.question(source, dest)?;
        question.multiple = self.remaining > 0;
        let (send, receive) = async_channel::bounded(1);
        if self.requests.send((question, send)).await.is_err() {
            return Ok(Choice::Skip);
        }
        let Ok(answer) = receive.recv().await else {
            return Ok(Choice::Skip);
        };
        if answer.apply_all && self.remaining > 0 {
            self.repeat = Some(answer.choice);
            self.folders_confirmed = conflict.directory;
        }
        Ok(answer.choice)
    }
}

pub(super) struct Question {
    pub message: &'static str,
    pub detail: String,
    pub choices: Vec<Choice>,
    multiple: bool,
}

impl Question {
    pub async fn present(
        self,
        shelf: &WeakEntity<ShelfWindow>,
        cx: &mut AsyncWindowContext,
    ) -> Option<Answer> {
        if self.multiple {
            #[cfg(target_os = "macos")]
            if let Some(parent) = shelf
                .update_in(cx, |_, window, _| {
                    crate::macos::view(window).and_then(|view| view.window())
                })
                .ok()?
            {
                let labels = self
                    .choices
                    .iter()
                    .map(|choice| tr(choice.key()))
                    .collect::<Vec<_>>();
                let (index, apply_all) = crate::macos::transfer::ask_conflict(
                    parent,
                    &tr(self.message),
                    &self.detail,
                    &labels,
                    &tr("transfer-apply-all"),
                )
                .await?;
                shelf.upgrade()?;
                return Some(Answer {
                    choice: *self.choices.get(index)?,
                    apply_all,
                });
            }
            #[cfg(any(target_os = "linux", windows))]
            if let Some(reply) = shelf
                .update_in(cx, |_, window, cx| {
                    crate::platform::prompt::present(
                        window,
                        cx,
                        PromptLevel::Warning,
                        &tr(self.message),
                        Some(&self.detail),
                        &self.choices.iter().map(Choice::button).collect::<Vec<_>>(),
                        Some(&tr("transfer-apply-all")),
                    )
                })
                .ok()?
            {
                let (index, apply_all) = reply.await?;
                shelf.upgrade()?;
                return Some(Answer {
                    choice: *self.choices.get(index)?,
                    apply_all,
                });
            }
            return super::dialog::present(self, shelf, cx).await;
        }
        let response = shelf
            .update_in(cx, |_view, window, cx| {
                let buttons: Vec<_> = self.choices.iter().map(Choice::button).collect();
                crate::ui::components::prompt::ask(
                    window,
                    PromptLevel::Warning,
                    &tr(self.message),
                    Some(&self.detail),
                    &buttons,
                    cx,
                )
            })
            .ok()?;
        let answer = response.await;
        shelf.upgrade()?;
        Some(Answer {
            choice: *self.choices.get(answer.ok()?)?,
            apply_all: false,
        })
    }
}

impl Choice {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Skip => "transfer-skip",
            Self::Replace => "transfer-replace",
            Self::KeepBoth => "transfer-keep-both",
        }
    }

    fn button(&self) -> PromptButton {
        let label = tr(self.key());
        match self {
            Self::Skip => PromptButton::cancel(label),
            Self::Replace => PromptButton::new(label),
            Self::KeepBoth => PromptButton::ok(label),
        }
    }
}

#[derive(PartialEq)]
pub(super) struct Conflict {
    id: Identity,
    directory: bool,
    len: u64,
    modified: Option<SystemTime>,
}

impl Conflict {
    pub fn at(dest: &Path) -> io::Result<Option<Self>> {
        match Identity::at(dest) {
            Ok((id, meta)) => Ok(Some(Self {
                id,
                directory: meta.is_dir(),
                len: meta.len(),
                modified: meta.modified().ok(),
            })),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn question(&self, source: &Path, dest: &Path) -> io::Result<Question> {
        let mut choices = vec![Choice::Skip];
        let key = if self.contains(source)? {
            "transfer-same"
        } else {
            choices.push(Choice::Replace);
            if self.directory {
                "transfer-folder-conflict"
            } else {
                "transfer-conflict"
            }
        };
        choices.push(Choice::KeepBoth);
        let label = |path: &Path| {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            name.replace(char::is_control, " ")
        };
        let parent = |p: &Path| p.parent().map(label).unwrap_or_default();
        Ok(Question {
            message: key,
            multiple: false,
            detail: format!("{}\n{} → {}", label(dest), parent(source), parent(dest)),
            choices,
        })
    }

    // Replacing a directory containing the source would also destroy the source.
    fn contains(&self, source: &Path) -> io::Result<bool> {
        if Identity::at(source)?.0 == self.id {
            return Ok(true);
        }
        if self.directory
            && let Some(parent) = source.parent()
        {
            for ancestor in parent.canonicalize()?.ancestors() {
                if Identity::at(ancestor)?.0 == self.id {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn replace(
        &self,
        dest: &Path,
        publish: impl FnOnce() -> Result<(), String>,
        warnings: &mut Vec<String>,
    ) -> Result<(), String> {
        let unchanged = |path: &Path| match Self::at(path) {
            Ok(Some(current)) if current == *self => Ok(()),
            _ => Err(tr("transfer-changed")),
        };
        unchanged(dest)?;
        // Keep the old item on the same volume until the no-clobber transfer succeeds.
        let backup = dest.with_file_name(format!(".readydrop-{}", uuid::Uuid::new_v4()));
        rename_new(dest, &backup).map_err(|e| e.to_string())?;
        let recovery = |e| format!("{e}\n{} {}", tr("transfer-backup"), backup.display());
        if let Err(error) = unchanged(&backup).and_then(|_| publish()) {
            return match rename_new(&backup, dest) {
                Ok(()) => Err(error),
                Err(_) => Err(recovery(error)),
            };
        }
        // A cleanup failure must not undo the successful move in the shelf.
        if let Err(error) = unchanged(&backup).and_then(|_| {
            if self.directory {
                fs::remove_dir_all(&backup)
            } else {
                fs::remove_file(&backup)
            }
            .map_err(|e| e.to_string())
        }) {
            warnings.push(recovery(error));
        }
        Ok(())
    }
}

pub(crate) fn available_name(dest: &Path, directory: bool) -> io::Result<PathBuf> {
    available_name_avoiding(dest, directory, |_| false)
}

pub(crate) fn available_name_avoiding(
    dest: &Path,
    directory: bool,
    reserved: impl Fn(&Path) -> bool,
) -> io::Result<PathBuf> {
    let stem = if directory {
        dest.file_name()
    } else {
        dest.file_stem()
    }
    .ok_or(io::ErrorKind::InvalidInput)?;
    for index in 2u64.. {
        let mut name = stem.to_owned();
        name.push(format!(" ({index})"));
        if !directory && let Some(extension) = dest.extension() {
            name.push(".");
            name.push(extension);
        }
        let candidate = dest.with_file_name(name);
        if reserved(&candidate) {
            continue;
        }
        match candidate.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(candidate),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_offers_to_replace_the_source_or_its_parent() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("notes");
        fs::create_dir(&parent).unwrap();
        let source = parent.join("notes");
        fs::write(&source, "original").unwrap();
        for dest in [&source, &parent] {
            let conflict = Conflict::at(dest).unwrap().unwrap();
            let prompt = conflict.question(&source, dest).unwrap();
            assert!(prompt.choices == [Choice::Skip, Choice::KeepBoth]);
        }
    }

    #[test]
    fn rejects_a_changed_destination_and_restores_it_on_failure() {
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("file");
        fs::write(&dest, "original").unwrap();
        let conflict = Conflict::at(&dest).unwrap().unwrap();
        let mut warnings = Vec::new();
        assert!(
            conflict
                .replace(&dest, || Err("failed".into()), &mut warnings)
                .is_err()
        );
        assert_eq!(fs::read(&dest).unwrap(), b"original");
        fs::write(&dest, "changed while waiting").unwrap();
        assert!(
            conflict
                .replace(&dest, || panic!("stale approval"), &mut warnings)
                .is_err()
        );
        assert_eq!(fs::read(&dest).unwrap(), b"changed while waiting");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        assert!(warnings.is_empty());
    }

    #[test]
    fn failed_rollback_preserves_both_versions_and_reports_the_backup() {
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("file");
        fs::write(&dest, "original").unwrap();
        let conflict = Conflict::at(&dest).unwrap().unwrap();
        let error = conflict
            .replace(
                &dest,
                || {
                    fs::write(&dest, "another writer").unwrap();
                    Err("failed".into())
                },
                &mut Vec::new(),
            )
            .unwrap_err();
        let backup = fs::read_dir(temp.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p != &dest)
            .unwrap();
        assert!(error.contains(backup.to_str().unwrap()));
        assert_eq!(fs::read(&dest).unwrap(), b"another writer");
        assert_eq!(fs::read(backup).unwrap(), b"original");
    }

    #[test]
    fn keeps_dotfiles_extensions_and_dotted_directory_names() {
        let temp = tempfile::tempdir().unwrap();
        for (name, dir, expected) in [
            (".env", false, ".env (2)"),
            ("Änderung.tar.gz", false, "Änderung.tar (2).gz"),
            ("photos.2026", true, "photos.2026 (2)"),
        ] {
            assert_eq!(
                available_name(&temp.path().join(name), dir).unwrap(),
                temp.path().join(expected)
            );
        }
    }
}
