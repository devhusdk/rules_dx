use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::OnceCell;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_depcheck::DepcheckError;
use dx_ecosystems::Language;
use dx_error::{DxError, Location};
use dx_lockfiles::pnpm::{self, Absence, Dependency, Doubt, Lock};
use std::path::Path;

use crate::update_graph::{Links, package_link};
use crate::update_unused::{depcheck_failed, manifest_dir};

pub(super) struct Peers<'set> {
    eco: Language,
    lock: OnceCell<Result<Lock, DxError>>,
    set: &'set ResolvedSet,
    workspace: &'set Path,
}

impl<'set> Peers<'set> {
    pub(super) const fn new(workspace: &'set Path, set: &'set ResolvedSet, eco: Language) -> Self {
        Self {
            eco,
            lock: OnceCell::new(),
            set,
            workspace,
        }
    }

    pub(super) fn needed(&self, dir: &str, links: &Links<'_>) -> Result<BTreeSet<&str>, DxError> {
        let path = self.set.locks.first().ok_or_else(|| {
            DxError::failure(format!(
                "dependency set {} names no lock, so the peers its packages need are unknown",
                self.set.name
            ))
        })?;
        let lock = self.lock(path)?;
        let root = manifest_dir(path);
        let needed_in = |place: &str, entries: &[Dependency], passed: &BTreeSet<&str>| {
            lock.needed_peers(entries, &|name| {
                passed.contains(name) || links.uses(&package_link(place, name))
            })
            .map_err(|error| unusable(path, &error))
        };
        let importers = importers(lock, root);
        for manifest in &self.set.manifests {
            let place = manifest_dir(manifest);
            if place == dir || dir == root {
                self.check_locked(path, lock, manifest, importers.get(place).copied())?;
            }
        }
        let entries = importers.get(dir).copied().unwrap_or_default();
        let mut passed = BTreeSet::new();
        // Why: pnpm gives a workspace package the root's dependency for a peer it does not declare.
        if dir == root {
            for (place, theirs) in importers.iter().filter(|(place, _)| *place != dir) {
                let peers = needed_in(place, theirs, &BTreeSet::new())?;
                passed.extend(
                    peers
                        .into_iter()
                        .filter(|peer| theirs.iter().all(|entry| entry.name != *peer)),
                );
            }
        }
        let mut needed = needed_in(dir, entries, &passed)?;
        needed.append(&mut passed);
        Ok(needed)
    }

    pub(super) fn doubts(&self, manifest: &str) -> Result<BTreeMap<String, Doubt>, DxError> {
        let Some(path) = self
            .set
            .locks
            .first()
            .filter(|path| self.workspace.join(path).is_file())
        else {
            return Ok(BTreeMap::new());
        };
        let lock = self.lock(path)?;
        let importers = importers(lock, manifest_dir(path));
        let Some(locked) = importers.get(manifest_dir(manifest)) else {
            return Ok(BTreeMap::new());
        };
        Ok(self
            .absent(lock, manifest, locked)?
            .into_iter()
            .filter_map(|(name, absence)| match absence {
                Absence::Unsure(doubt) => Some((name, doubt)),
                Absence::LeftOut | Absence::Unexplained => None,
            })
            .collect())
    }

    fn lock(&self, path: &str) -> Result<&Lock, DxError> {
        self.lock
            .get_or_init(|| read(self.workspace, path))
            .as_ref()
            .map_err(Clone::clone)
    }

    fn check_locked(
        &self,
        path: &str,
        lock: &Lock,
        manifest: &str,
        entries: Option<&[Dependency]>,
    ) -> Result<(), DxError> {
        let stale = |detail: &str| {
            let message = format!(
                "read {path}: {detail}; refresh the lock with `dx update --apply {}`",
                self.set.name
            );
            located(path, None, DxError::failure(message))
        };
        let locked = entries.ok_or_else(|| stale(&format!("no importer for {manifest}")))?;
        let missing: Vec<String> = self
            .absent(lock, manifest, locked)?
            .into_iter()
            .filter(|&(_, absence)| absence == Absence::Unexplained)
            .map(|(name, _)| name)
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(stale(&format!(
            "no entry for {}, declared in {manifest}",
            missing.join(", ")
        )))
    }

    fn absent(
        &self,
        lock: &Lock,
        manifest: &str,
        locked: &[Dependency],
    ) -> Result<Vec<(String, Absence)>, DxError> {
        let unreadable = |error| depcheck_failed(self.workspace, manifest, None, error);
        let file = self.workspace.join(manifest);
        let missing: Vec<String> = dx_depcheck::declared(self.eco, &file)
            .map_err(unreadable)?
            .into_iter()
            .map(|dep| dep.hub)
            .filter(|name| locked.iter().all(|entry| entry.name != *name))
            .collect();
        if missing.is_empty() {
            return Ok(Vec::new());
        }
        let text = dx_conflict::read_to_string(&file)
            .map_err(|error| unreadable(DepcheckError::ManifestIo(error)))?;
        let project = serde_json::from_str(&text)
            .map_err(|error| unreadable(DepcheckError::ManifestJson(error)))?;
        Ok(missing
            .into_iter()
            .map(|name| {
                let absence = lock.omissions.absence(&project, &name);
                (name, absence)
            })
            .collect())
    }
}

fn importers<'lock>(lock: &'lock Lock, root: &str) -> BTreeMap<String, &'lock [Dependency]> {
    lock.importers
        .iter()
        .map(|(key, entries)| (below(root, key), entries.as_slice()))
        .collect()
}

fn read(workspace: &Path, path: &str) -> Result<Lock, DxError> {
    let text = dx_conflict::read_to_string(workspace.join(path)).map_err(|error| {
        let message = format!("read {path}: {error}");
        located(path, None, DxError::from_io(message, &error))
    })?;
    pnpm::lock(&text)
        .map_err(|error| unusable(path, &error))?
        .ok_or_else(|| {
            let message = format!("read {path}: the file is empty");
            located(path, None, DxError::failure(message))
        })
}

fn unusable(path: &str, error: &dx_lockfiles::Error) -> DxError {
    let message = format!("read {path}: {error}");
    located(path, error.line(), DxError::failure(message))
}

fn located(path: &str, line: Option<usize>, error: DxError) -> DxError {
    error.with_location(Some(Location::new(path).with_line(line)))
}

fn below(root: &str, key: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in root.split('/').chain(key.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop();
            }
            name => parts.push(name),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::below;

    #[test]
    fn an_importer_is_found_from_the_folder_of_the_lock() {
        for (root, key, dir) in [
            ("", ".", ""),
            ("", "web", "web"),
            ("js", ".", "js"),
            ("js", "packages/ui", "js/packages/ui"),
            ("js/app", "../lib", "js/lib"),
        ] {
            assert_eq!(below(root, key), dir, "{root:?} {key:?}");
        }
    }
}
