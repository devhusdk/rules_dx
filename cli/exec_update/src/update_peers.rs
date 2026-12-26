use alloc::collections::BTreeSet;
use core::cell::OnceCell;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_error::{DxError, Location};
use dx_lockfiles::pnpm::{self, Dependency, Lock};
use std::path::Path;

use crate::update_graph::{Links, package_link};

pub(super) struct Peers<'set> {
    lock: OnceCell<Result<Lock, DxError>>,
    set: &'set ResolvedSet,
    workspace: &'set Path,
}

impl<'set> Peers<'set> {
    pub(super) const fn new(workspace: &'set Path, set: &'set ResolvedSet) -> Self {
        Self {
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
        let lock = self
            .lock
            .get_or_init(|| read(self.workspace, path))
            .as_ref()
            .map_err(Clone::clone)?;
        let root = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let needed_in = |place: &str, entries: &[Dependency], passed: &BTreeSet<&str>| {
            lock.needed_peers(entries, &|name| {
                passed.contains(name) || links.uses(&package_link(place, name))
            })
            .map_err(|error| unusable(path, &error))
        };
        let mut own = None;
        let mut others = Vec::new();
        for (key, entries) in &lock.importers {
            let place = below(root, key);
            if place == dir {
                own = Some(entries);
            } else {
                others.push((place, entries));
            }
        }
        let entries = own.ok_or_else(|| {
            let detail = format!("no importer for {dir:?}");
            located(
                path,
                None,
                DxError::failure(format!("read {path}: {detail}")),
            )
        })?;
        let mut passed = BTreeSet::new();
        // Why: pnpm gives a workspace package the root's dependency for a peer it does not declare.
        if dir == root {
            for (place, theirs) in others {
                let peers = needed_in(&place, theirs, &BTreeSet::new())?;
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
