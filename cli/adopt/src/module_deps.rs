use alloc::collections::BTreeSet;
use std::fs::read_to_string;
use std::path::Path;

use dx_atomic_fs::path_io::PathIoError;
use dx_error::{DxError, Location};

use crate::AdoptError;
use crate::includes::include_text;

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
    dx_module_bazel::rules_dx_repo(root).map_err(|detail| AdoptError::LoadModuleFile { detail })
}

#[inline]
pub fn module_text(root: &Path) -> Result<String, AdoptError> {
    dx_module_bazel::read_module(&root.join("MODULE.bazel"))
        .map_err(|error| unreadable(root, &error))
}

fn unreadable(root: &Path, error: &PathIoError) -> AdoptError {
    AdoptError::LoadModuleFile {
        detail: DxError::failure(error.to_string())
            .with_location(Some(Location::within(root, error.path()))),
    }
}

fn load_calls(root: &Path, call_name: &str) -> BTreeSet<String> {
    let Ok(text) = read_to_string(root.join("MODULE.bazel")) else {
        return BTreeSet::new();
    };
    let Ok(modules) =
        dx_module_bazel::load_with_includes(&text, &|label: &str| include_text(root, label))
    else {
        return BTreeSet::new();
    };
    modules
        .iter()
        .flat_map(dx_module_bazel::ModuleFile::calls)
        .filter(|call| call.name == call_name)
        .filter_map(|call| call.str("name").map(str::to_owned))
        .collect()
}
