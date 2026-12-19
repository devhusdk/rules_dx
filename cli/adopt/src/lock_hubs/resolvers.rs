use super::ResolverSet;
use super::lookup::refuse;
use super::paths::root_match;
use crate::AdoptError;
use crate::dependency_sets;
use crate::source_tree::SourceTree;
use std::fs;
use std::path::Path;

pub(crate) fn pinned_by_rules_jvm_external(root: &Path, locks: &[String]) -> bool {
    locks.first().is_some_and(|lock| {
        fs::read(root.join(lock))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|value| value.get("__INPUT_ARTIFACTS_HASH").is_some())
    })
}

#[inline]
pub fn resolver_sets(tree: &SourceTree) -> Result<Vec<ResolverSet>, AdoptError> {
    let Some(registry) = tree.dependency_sets().map_err(refuse)? else {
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
        let dir = dependency_sets::manifest_dir(&set.manifests);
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
