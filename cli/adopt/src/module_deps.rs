use alloc::collections::BTreeSet;
use std::fs::read_to_string;
use std::path::Path;

use dx_module_bazel::include_rel;

use crate::AdoptError;

#[inline]
#[must_use]
pub fn module_deps(root: &Path) -> BTreeSet<String> {
    let mut deps = load_calls(root, "bazel_dep");
    deps.extend(load_calls(root, "module"));
    deps
}

#[inline]
#[must_use]
pub fn is_rules_dx_root(root: &Path) -> bool {
    load_calls(root, "module").contains("rules_dx")
}

pub(crate) fn rules_dx_repo(root: &Path) -> Result<String, AdoptError> {
    dx_module_bazel::rules_dx_repo(root).map_err(|error| AdoptError::LoadModuleFile {
        detail: error.to_string(),
    })
}

pub(crate) fn module_text(root: &Path) -> Result<String, AdoptError> {
    dx_module_bazel::read_module(&root.join("MODULE.bazel")).map_err(|error| {
        AdoptError::LoadModuleFile {
            detail: error.to_string(),
        }
    })
}

fn load_calls(root: &Path, call_name: &str) -> BTreeSet<String> {
    let Ok(text) = read_to_string(root.join("MODULE.bazel")) else {
        return BTreeSet::new();
    };
    let read_include = |label: &str| -> Result<String, String> {
        let rel = include_rel("", label)?;
        read_to_string(root.join(rel))
            .map_err(|error| format!("cannot read included {label}: {error}"))
    };
    let Ok(modules) = dx_module_bazel::load_with_includes(&text, &read_include) else {
        return BTreeSet::new();
    };
    modules
        .iter()
        .flat_map(dx_module_bazel::ModuleFile::calls)
        .filter(|call| call.name == call_name)
        .filter_map(|call| call.str("name").map(str::to_owned))
        .collect()
}
