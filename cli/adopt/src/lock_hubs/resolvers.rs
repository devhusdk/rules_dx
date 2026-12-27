use super::ResolverSet;
use super::lookup::refuse_at;
use super::paths::{in_dir, root_matches};
use crate::AdoptError;
use crate::dependency_sets::{self, DependencySetsError};
use crate::module_deps::rules_dx_repo;
use crate::source_tree::SourceTree;
use core::iter;
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Ecosystem;
use dx_error::DxError;
use dx_families::Hub;
use dx_module_bazel::respell_rules_dx;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

pub(crate) fn pinned_by_rules_jvm_external(root: &Path, locks: &[String]) -> bool {
    locks.first().is_some_and(|lock| {
        if_exists(fs::read(root.join(lock))).map_or(true, |found| {
            found.is_some_and(|bytes| {
                String::from_utf8_lossy(&bytes).contains("\"__INPUT_ARTIFACTS_HASH\"")
            })
        })
    })
}

pub(crate) fn sets_refused(error: &DependencySetsError) -> AdoptError {
    refuse_at(DxError::failure(error.to_string()).with_location(error.location()))
}

#[inline]
pub fn resolver_sets(tree: &SourceTree) -> Result<Vec<ResolverSet>, AdoptError> {
    let registry = tree
        .dependency_sets()
        .map_err(|error| sets_refused(&error))?;
    let root = tree.root();
    let repo = rules_dx_repo(root)?;
    let mut out = Vec::new();
    for set in registry.iter().flat_map(|found| &found.sets) {
        let Some(hub) = dx_families::hub(set.ecosystem.name()) else {
            continue;
        };
        if set.ecosystem.name() == "maven" && pinned_by_rules_jvm_external(root, &set.locks) {
            continue;
        }
        let dir = set.dir();
        let applies = dependency_sets::resolver_applies(root, hub, &dir);
        let members = if set.ecosystem == Ecosystem::Cabal {
            dependency_sets::locked_members(root, set).map_err(|error| sets_refused(&error))?
        } else {
            Vec::new()
        };
        out.extend(
            resolver_set(hub, &repo, dir, &set.name, applies)
                .map(|found| ResolverSet { members, ..found }),
        );
    }
    Ok(out)
}

#[inline]
pub fn lock_inputs(root: &Path, sets: &[ResolverSet]) -> io::Result<BTreeMap<String, Vec<u8>>> {
    let mut found = BTreeMap::new();
    for set in sets {
        let Some(hub) = dx_families::hub(set.ecosystem) else {
            continue;
        };
        for pattern in iter::once(&hub.manifest)
            .chain(&hub.sources)
            .chain(&hub.state)
        {
            for name in root_matches(&root.join(&set.dir), pattern)? {
                let path = in_dir(&set.dir, &name);
                let bytes = fs::read(root.join(&path))?;
                let _known = found.insert(path, bytes);
            }
        }
        for member in &set.members {
            let _known = found.insert(member.clone(), fs::read(root.join(member))?);
        }
    }
    Ok(found)
}

fn resolver_set(
    hub: &'static Hub,
    repo: &str,
    dir: String,
    name: &str,
    applies: Result<bool, DependencySetsError>,
) -> Option<ResolverSet> {
    let resolver = hub.resolver.as_deref()?;
    let unread = match applies {
        Ok(true) => None,
        Ok(false) => return None,
        Err(error) => Some(error),
    };
    Some(ResolverSet {
        dir,
        ecosystem: &hub.ecosystem,
        manifest: &hub.manifest,
        members: Vec::new(),
        name: name.to_owned(),
        resolver: respell_rules_dx(repo, resolver),
        unread,
    })
}
