use alloc::collections::{BTreeMap, BTreeSet};
use dx_adopt::dependency_sets::{ResolvedSet, ResolvedTarget};
use dx_atomic_fs::path_io::read_if_exists;
use dx_path_resolve::workspace;
use dx_process::root_lock;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

struct GuardedFile {
    before: Option<Vec<u8>>,
    rel: String,
    stored: PathBuf,
}

impl GuardedFile {
    fn changed(&self, workspace: &Path) -> bool {
        let now = workspace::resolve_target_in_workspace(workspace, &self.rel);
        now.ok().as_ref() != Some(&self.stored)
            || read_if_exists(&self.stored).ok().as_ref() != Some(&self.before)
    }

    fn take(workspace: &Path, rel: &str) -> io::Result<Self> {
        let stored = workspace::resolve_target_in_workspace(workspace, rel)?;
        Ok(Self {
            before: read_if_exists(&stored)?,
            rel: rel.to_owned(),
            stored,
        })
    }

    fn undo(&self, workspace: &Path) -> io::Result<()> {
        let at = workspace.join(&self.rel);
        let now = workspace::resolve_target_in_workspace(workspace, &self.rel);
        let moved = now.ok().as_ref() != Some(&self.stored);
        // Why: a replaced link could lead the write out of the workspace.
        if moved && fs::symlink_metadata(&at).is_ok_and(|metadata| metadata.is_symlink()) {
            fs::remove_file(&at)?;
        }
        let target = if moved { &at } else { &self.stored };
        match self.before {
            Some(ref bytes) => dx_atomic_fs::write_atomic(target, bytes),
            None => match fs::remove_file(target) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                Ok(()) | Err(_) => Ok(()),
            },
        }
    }
}

#[derive(Default)]
pub(super) struct Rollback {
    restored: Vec<String>,
    stuck: Vec<String>,
}

impl Rollback {
    fn merge(&mut self, other: Self) {
        self.restored.extend(other.restored);
        self.stuck.extend(other.stuck);
    }

    pub(super) fn summary(&self) -> Option<String> {
        let restored =
            (!self.restored.is_empty()).then(|| format!("{} (restored)", self.restored.join(", ")));
        let parts: Vec<String> = restored
            .into_iter()
            .chain(self.stuck.iter().cloned())
            .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

pub(super) struct FileGuard {
    files: Vec<GuardedFile>,
}

impl FileGuard {
    pub(super) fn changed(&self, workspace: &Path) -> Vec<String> {
        self.files
            .iter()
            .filter(|file| file.changed(workspace))
            .map(|file| file.rel.clone())
            .collect()
    }

    pub(super) fn restore(&self, workspace: &Path) -> Rollback {
        let mut rollback = Rollback::default();
        for file in self.files.iter().filter(|file| file.changed(workspace)) {
            let rel = &file.rel;
            match file.undo(workspace) {
                Ok(()) => rollback.restored.push(rel.clone()),
                Err(error) if file.before.is_some() => rollback.stuck.push(format!(
                    "{rel} (not restored: {error}; check it with `git diff`)"
                )),
                Err(error) => rollback
                    .stuck
                    .push(format!("{rel} (not removed: {error}; delete it)")),
            }
        }
        rollback
    }

    pub(super) fn take<'input, I>(workspace: &Path, paths: I) -> Self
    where
        I: IntoIterator<Item = &'input str>,
    {
        let unique: BTreeSet<&str> = paths.into_iter().collect();
        let files = unique
            .into_iter()
            .filter_map(|rel| match GuardedFile::take(workspace, rel) {
                Ok(file) => Some(file),
                Err(error) => {
                    // Why: restoring a file that could not be read would delete it.
                    tracing::warn!(%error, path = rel, "cannot guard the file");
                    None
                }
            })
            .collect();
        Self { files }
    }
}

pub(super) fn set_files(set: &ResolvedSet) -> impl Iterator<Item = &str> {
    set.manifests.iter().chain(&set.locks).map(String::as_str)
}

pub(super) struct ApplyGuard {
    root: FileGuard,
    sets: BTreeMap<String, FileGuard>,
    shared: FileGuard,
    sharing: BTreeSet<String>,
}

impl ApplyGuard {
    pub(super) fn changed_in(&self, workspace: &Path, set: &str) -> Vec<String> {
        self.sets
            .get(set)
            .into_iter()
            .chain(self.shares(set).then_some(&self.shared))
            .chain([&self.root])
            .flat_map(|guard| guard.changed(workspace))
            .collect()
    }

    pub(super) fn restore_all(&self, workspace: &Path) -> Rollback {
        let mut rollback = Rollback::default();
        for guard in self.sets.values() {
            rollback.merge(guard.restore(workspace));
        }
        rollback.merge(self.restore_shared(workspace));
        rollback.merge(self.restore_root(workspace));
        rollback
    }

    pub(super) fn restore_root(&self, workspace: &Path) -> Rollback {
        self.root.restore(workspace)
    }

    pub(super) fn restore_set(&self, workspace: &Path, set: &str) -> Rollback {
        self.sets
            .get(set)
            .map_or_else(Rollback::default, |guard| guard.restore(workspace))
    }

    pub(super) fn restore_shared(&self, workspace: &Path) -> Rollback {
        self.shared.restore(workspace)
    }

    pub(super) fn shared_changed(&self, workspace: &Path) -> Vec<String> {
        self.shared.changed(workspace)
    }

    pub(super) fn shares(&self, set: &str) -> bool {
        self.sharing.contains(set)
    }

    pub(super) fn sharing(&self) -> impl Iterator<Item = &str> {
        self.sharing.iter().map(String::as_str)
    }

    pub(super) fn take(workspace: &Path, targets: &[ResolvedTarget]) -> Self {
        let sharing = || {
            targets
                .iter()
                .map(|target| &target.set)
                .filter(|set| set.ecosystem.shared_manifest())
        };
        let sets = targets
            .iter()
            .map(|target| {
                let set = &target.set;
                // Why: other sets may edit a shared manifest in the same run and must keep their edits.
                let guard = if set.ecosystem.shared_manifest() {
                    FileGuard::take(workspace, set.locks.iter().map(String::as_str))
                } else {
                    FileGuard::take(workspace, set_files(set))
                };
                (set.name.clone(), guard)
            })
            .collect();
        Self {
            root: FileGuard::take(workspace, [root_lock::ROOT_LOCK]),
            sets,
            shared: FileGuard::take(
                workspace,
                sharing().flat_map(|set| set.manifests.iter().map(String::as_str)),
            ),
            sharing: sharing().map(|set| set.name.clone()).collect(),
        }
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
