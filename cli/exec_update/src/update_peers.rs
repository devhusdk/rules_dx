use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::OnceCell;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_adopt::{PnpmProjects, pnpm_importers, pnpm_lock_unusable, read_pnpm_lock};
use dx_depcheck::depcheck_failed;
use dx_error::{DxError, Location};
use dx_lockfiles::pnpm::{Absence, Dependency, Doubt, Lock};
use std::path::Path;

use crate::update_graph::{Links, package_link};
use crate::update_unused::manifest_dir;

type Doubts = BTreeMap<String, Doubt>;

pub(super) struct Peers<'set> {
    doubts: OnceCell<Result<BTreeMap<&'set str, Doubts>, DxError>>,
    lock: OnceCell<Result<Lock, DxError>>,
    projects: PnpmProjects<'set>,
    set: &'set ResolvedSet,
    workspace: &'set Path,
}

pub(super) struct Needs<'peers> {
    pub peers: BTreeSet<&'peers str>,
    pub suspect: Option<Suspect<'peers>>,
}

#[derive(Clone, Copy)]
pub(super) struct Suspect<'peers> {
    pub doubt: Doubt,
    pub manifest: &'peers str,
    pub name: &'peers str,
}

impl<'set> Peers<'set> {
    pub(super) fn new(workspace: &'set Path, set: &'set ResolvedSet) -> Self {
        Self {
            doubts: OnceCell::new(),
            lock: OnceCell::new(),
            projects: PnpmProjects::new(workspace, &set.manifests),
            set,
            workspace,
        }
    }

    pub(super) fn needed(&self, dir: &str, links: &Links<'_>) -> Result<Needs<'_>, DxError> {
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
            .map_err(|error| pnpm_lock_unusable(path, &error))
        };
        let importers = pnpm_importers(lock, root);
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
        let mut peers = needed_in(dir, entries, &passed)?;
        peers.append(&mut passed);
        let mut suspect = None;
        for (&manifest, doubts) in self.all_doubts()? {
            if doubts.is_empty() {
                continue;
            }
            let place = manifest_dir(manifest);
            let elsewhere = if place == dir {
                None
            } else {
                let theirs = importers.get(place).copied().unwrap_or_default();
                Some(needed_in(place, theirs, &BTreeSet::new())?)
            };
            let wanted = elsewhere.as_ref().unwrap_or(&peers);
            for (name, &doubt) in doubts {
                let reaches_dir = place == dir
                    || dir == root
                    || doubt == Doubt::WorkspaceLink
                    || self.projects.names()?.contains(name);
                if reaches_dir && (links.may_use(place, name) || wanted.contains(name.as_str())) {
                    suspect = Some(Suspect {
                        doubt,
                        manifest,
                        name,
                    });
                    break;
                }
            }
            if suspect.is_some() {
                break;
            }
        }
        Ok(Needs { peers, suspect })
    }

    pub(super) fn may_run_in_script(&self, manifest: &str, name: &str) -> Result<bool, DxError> {
        let Some(path) = self.set.locks.first() else {
            return Ok(true);
        };
        let root = manifest_dir(path);
        let dir = manifest_dir(manifest);
        let mut is_scripted = false;
        // Why: pnpm puts the binaries of the lock's folder on the path of every package below it.
        for other in &self.set.manifests {
            if other == manifest || dir == root {
                is_scripted |=
                    dx_depcheck::may_run_commands(self.set.ecosystem, &self.workspace.join(other))
                        .map_err(|error| depcheck_failed(other, None, error))?;
            }
        }
        if !is_scripted {
            return Ok(false);
        }
        let lock = self.lock(path)?;
        let importers = pnpm_importers(lock, root);
        let entry = importers
            .get(dir)
            .and_then(|entries| entries.iter().find(|entry| entry.name == name));
        let Some(version) = entry.and_then(|found| found.version.split('(').next()) else {
            return Ok(true);
        };
        let package = lock.packages.iter().find(|package| {
            (package.name == name && package.reference == version)
                || version
                    .strip_prefix(package.name.as_str())
                    .and_then(|rest| rest.strip_prefix('@'))
                    == Some(package.reference.as_str())
        });
        Ok(package.is_none_or(|found| found.has_bin))
    }

    pub(super) fn declares_peer(&self, manifest: &str, name: &str) -> Result<bool, DxError> {
        Ok(self
            .projects
            .manifest(manifest)?
            .get("peerDependencies")
            .is_some_and(|peers| peers.get(name).is_some()))
    }

    pub(super) fn doubts(&self, manifest: &str) -> Result<Option<&Doubts>, DxError> {
        Ok(self.all_doubts()?.get(manifest))
    }

    fn all_doubts(&self) -> Result<&BTreeMap<&'set str, Doubts>, DxError> {
        self.doubts
            .get_or_init(|| {
                self.set
                    .manifests
                    .iter()
                    .map(|manifest| Ok((manifest.as_str(), self.doubts_of(manifest)?)))
                    .collect()
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    fn doubts_of(&self, manifest: &str) -> Result<Doubts, DxError> {
        let Some(path) = self
            .set
            .locks
            .first()
            .filter(|path| self.workspace.join(path).is_file())
        else {
            return Ok(BTreeMap::new());
        };
        let lock = self.lock(path)?;
        let importers = pnpm_importers(lock, manifest_dir(path));
        let Some(locked) = importers.get(manifest_dir(manifest)) else {
            return Ok(BTreeMap::new());
        };
        Ok(self
            .projects
            .absent(path, lock, manifest, locked)?
            .into_iter()
            .filter_map(|(name, absence)| match absence {
                Absence::Unsure(doubt) => Some((name, doubt)),
                Absence::LeftOut | Absence::Unexplained => None,
            })
            .collect())
    }

    fn lock(&self, path: &str) -> Result<&Lock, DxError> {
        self.lock
            .get_or_init(|| read_pnpm_lock(self.workspace, path))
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
            DxError::failure(message).with_location(Some(Location::new(path)))
        };
        let locked = entries.ok_or_else(|| stale(&format!("no importer for {manifest}")))?;
        let missing: Vec<String> = self
            .projects
            .absent(path, lock, manifest, locked)?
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
}
