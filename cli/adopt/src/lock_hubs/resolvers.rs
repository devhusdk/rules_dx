use super::ResolverSet;
use super::lookup::refuse_at;
use super::paths::root_match;
use crate::AdoptError;
use crate::dependency_sets;
use crate::source_tree::SourceTree;
use dx_atomic_fs::path_io::if_exists;
use dx_error::DxError;
use std::fs;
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

#[inline]
pub fn resolver_sets(tree: &SourceTree) -> Result<Vec<ResolverSet>, AdoptError> {
    let Some(registry) = tree.dependency_sets().map_err(|error| {
        refuse_at(DxError::failure(error.to_string()).with_location(error.location()))
    })?
    else {
        return Ok(Vec::new());
    };
    let root = tree.root();
    let mut out = Vec::new();
    for set in &registry.sets {
        let Some(hub) = dx_families::hub(set.ecosystem.name()) else {
            continue;
        };
        let Some(resolver) = hub.resolver.as_deref() else {
            continue;
        };
        if set.ecosystem.name() == "maven" && pinned_by_rules_jvm_external(root, &set.locks) {
            continue;
        }
        if dependency_sets::flutter_pub_set(root, set.ecosystem, &set.manifests) {
            continue;
        }
        let dir = set.dir();
        if root_match(&root.join(&dir), &hub.manifest).is_some() {
            out.push(ResolverSet {
                dir,
                ecosystem: &hub.ecosystem,
                manifest: &hub.manifest,
                name: set.name.clone(),
                resolver,
            });
        }
    }
    Ok(out)
}
