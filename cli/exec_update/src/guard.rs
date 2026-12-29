use alloc::collections::{BTreeMap, BTreeSet};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, ResolvedTarget};
use dx_atomic_fs::path_io::read_if_exists;
use dx_error::DxError;
use dx_path_resolve::workspace;
use dx_process::root_lock;
use dx_process::runner::StopHold;
use dx_update::discover::cabal;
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
            Some(ref bytes) => dx_atomic_fs::write_dx_file(target, bytes),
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

fn not_restored(rel: &str, error: &io::Error) -> String {
    format!("{rel} (not restored: {error}; check it with `git diff`)")
}

pub(super) struct FileGuard {
    files: Vec<GuardedFile>,
    _hold: StopHold,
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
        self.restore_written(workspace, &[])
    }

    pub(super) fn restore_written(
        &self,
        workspace: &Path,
        written: &[(String, String)],
    ) -> Rollback {
        let mut rollback = Rollback::default();
        for file in self.files.iter().filter(|file| file.changed(workspace)) {
            let rel = &file.rel;
            let edited_since = written.iter().any(|(name, text)| {
                name == rel
                    && read_if_exists(&file.stored).ok().flatten().as_deref()
                        != Some(text.as_bytes())
            });
            if edited_since {
                rollback.stuck.push(format!(
                    "{rel} (not restored: it changed while dx ran; check it with `git diff`)"
                ));
                continue;
            }
            match file.undo(workspace) {
                Ok(()) => rollback.restored.push(rel.clone()),
                Err(error) if file.before.is_some() => {
                    rollback.stuck.push(not_restored(rel, &error));
                }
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
        let hold = StopHold::start();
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
        Self { files, _hold: hold }
    }
}

// Why: a Cabal project names no packages itself, the `.cabal` files beside it do.
pub(super) fn package_manifests(
    workspace: &Path,
    ecosystem: Ecosystem,
    manifests: &[String],
) -> Result<Vec<String>, DxError> {
    if ecosystem == Ecosystem::Cabal {
        cabal::cabal_files(workspace, manifests)
    } else {
        Ok(manifests.to_vec())
    }
}

fn set_files(workspace: &Path, set: &ResolvedSet) -> BTreeSet<String> {
    let packages = package_manifests(workspace, set.ecosystem, &set.manifests);
    if let Err(ref error) = packages {
        tracing::warn!(%error, set = set.name, "cannot guard the files that declare packages");
    }
    let listed = set.manifests.iter().chain(&set.locks).cloned();
    listed.chain(packages.unwrap_or_default()).collect()
}

pub(super) fn guard_set(workspace: &Path, set: &ResolvedSet) -> FileGuard {
    let files = set_files(workspace, set);
    FileGuard::take(workspace, files.iter().map(String::as_str))
}

pub(super) struct ApplyGuard {
    root: FileGuard,
    sets: BTreeMap<String, FileGuard>,
}

impl ApplyGuard {
    pub(super) fn changed_in(&self, workspace: &Path, set: &str) -> Vec<String> {
        self.sets
            .get(set)
            .into_iter()
            .chain([&self.root])
            .flat_map(|guard| guard.changed(workspace))
            .collect()
    }

    pub(super) fn restore_all(&self, workspace: &Path) -> Rollback {
        let mut rollback = Rollback::default();
        for guard in self.sets.values() {
            rollback.merge(guard.restore(workspace));
        }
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

    pub(super) fn take(workspace: &Path, targets: &[ResolvedTarget]) -> Self {
        Self {
            root: FileGuard::take(workspace, [root_lock::ROOT_LOCK]),
            sets: targets
                .iter()
                .map(|target| {
                    let set = &target.set;
                    (set.name.clone(), guard_set(workspace, set))
                })
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
