use alloc::collections::BTreeSet;
use dx_error::DxError;
use dx_module_bazel::load_labels;
use dx_path::label::repo_of;

use super::labels::main_repo;
use super::module_roots::main_repo_names;
use crate::source_tree::SourceTree;

#[inline]
pub fn build_file_labels(tree: &SourceTree) -> Result<BTreeSet<String>, DxError> {
    let names = main_repo_names(tree.root())?;
    let mut out = BTreeSet::new();
    for build in tree.build_files().iter() {
        let source = build
            .text
            .as_deref()
            .map_err(|error| DxError::infra(format!("cannot read {}: {error}", build.rel)))?;
        let labels = load_labels(source)
            .map_err(|error| DxError::failure(format!("{}: {error}", build.rel)))?;
        for label in labels {
            if repo_of(&label).is_some_and(|repo| !main_repo(repo, &names)) {
                let _inserted = out.insert(label);
            }
        }
    }
    Ok(out)
}
