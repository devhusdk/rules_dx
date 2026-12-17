use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::graph_cache::GraphCache;
use dx_adopt::ImplicitDependencies;
use dx_error::DxError;
use dx_path::state::RULE_GRAPH;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Stored {
    aspect_tools: BTreeMap<String, BTreeSet<String>>,
    configured: BTreeMap<String, BTreeSet<String>>,
    global: BTreeSet<String>,
    settings: BTreeMap<String, BTreeSet<String>>,
}

impl From<ImplicitDependencies> for Stored {
    fn from(found: ImplicitDependencies) -> Self {
        Self {
            aspect_tools: found.aspect_tools,
            configured: found.configured,
            global: found.global,
            settings: found.settings,
        }
    }
}

impl From<Stored> for ImplicitDependencies {
    fn from(stored: Stored) -> Self {
        Self {
            aspect_tools: stored.aspect_tools,
            configured: stored.configured,
            global: stored.global,
            settings: stored.settings,
        }
    }
}

#[inline]
pub fn implicit_dependencies(
    workspace: &Path,
    aspect_labels: &[String],
) -> Result<ImplicitDependencies, DxError> {
    let mut argv = vec!["dx".to_owned(), "implicit-dependencies".to_owned()];
    argv.extend(aspect_labels.iter().cloned());
    let cache = GraphCache::pooled(workspace, &format!("{RULE_GRAPH}/implicit"), &argv);
    if let Some(stored) = cache
        .read()
        .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
    {
        return Ok(stored.into());
    }
    let stored = Stored::from(dx_adopt::implicit_dependencies(workspace, aspect_labels)?);
    if let Ok(body) = serde_json::to_vec(&stored) {
        cache.write(&body);
    }
    Ok(stored.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_path::state;
    use dx_test_scratch::write_settled as write;

    fn entries(root: &Path) -> usize {
        std::fs::read_dir(state::local_dir(root).join(RULE_GRAPH).join("implicit"))
            .map_or(0, Iterator::count)
    }

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-resolve-implicit-cache-");
        write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(scratch.path(), ".bazelrc", "build --//:flag=//:value\n").unwrap();
        write(scratch.path(), "BUILD.bazel", "").unwrap();
        write(scratch.path(), "a.py", "x = 1\n").unwrap();
        scratch
    }

    #[test]
    fn a_warm_run_reads_the_cache_until_a_graph_input_changes() {
        let scratch = workspace();
        let root = scratch.path();
        let first = implicit_dependencies(root, &[]).unwrap();
        assert_ne!(first, ImplicitDependencies::default());
        assert_eq!(entries(root), 1);
        assert_eq!(implicit_dependencies(root, &[]).unwrap(), first);
        assert_eq!(entries(root), 1);

        write(root, "a.py", "x = 2\n").unwrap();
        assert_eq!(implicit_dependencies(root, &[]).unwrap(), first);
        assert_eq!(entries(root), 1, "a source edit keeps the entry");
        write(root, ".bazelrc", "build --//:flag=//:other\n").unwrap();
        let changed = implicit_dependencies(root, &[]).unwrap();
        assert_ne!(changed, first);
        assert_eq!(entries(root), 2);
    }
}
