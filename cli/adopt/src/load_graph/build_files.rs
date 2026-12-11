use alloc::collections::BTreeSet;
use dx_error::DxError;
use dx_module_bazel::load_labels;
use dx_path::label::repo_of;
use std::path::Path;

use super::labels::main_repo;
use super::module_roots::module_roots;
use super::source::{read, walk_workspace};

/// Returns the external labels that BUILD files load.
///
/// # Errors
///
/// Fails when a BUILD file cannot be read or parsed.
#[inline]
pub fn build_file_labels(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    let names = module_roots(workspace)?.names;
    let mut out = BTreeSet::new();
    for (rel, _) in build_files(workspace)? {
        let Some(source) = read(workspace, &rel)? else {
            continue;
        };
        let labels =
            load_labels(&source).map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
        for label in labels {
            if repo_of(&label).is_some_and(|repo| !main_repo(repo, &names)) {
                let _inserted = out.insert(label);
            }
        }
    }
    Ok(out)
}

pub(super) fn build_files(workspace: &Path) -> Result<Vec<(String, String)>, DxError> {
    let mut found: Vec<(String, String)> = Vec::new();
    walk_workspace(workspace, &[".git"], |name, rel, dir| {
        if matches!(name, "BUILD" | "BUILD.bazel") && workspace.join(rel).is_file() {
            found.push((rel.to_owned(), dir.to_owned()));
        }
        false
    })?;
    found.sort();
    Ok(found)
}
