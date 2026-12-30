use alloc::collections::BTreeSet;
use dx_error::{DxError, Location};
use dx_module_bazel::build_labels;
use dx_path::label::repo_of;

use super::labels::main_repo;
use super::module_roots::main_repo_names;
use crate::error::path_problem;
use crate::source_tree::SourceTree;

#[derive(Debug, Default, Eq, PartialEq)]
pub struct ForeignLabels {
    pub browsers: BTreeSet<String>,
    pub loads: BTreeSet<String>,
    pub named: BTreeSet<String>,
}

#[inline]
pub fn build_file_labels(tree: &SourceTree) -> Result<ForeignLabels, DxError> {
    let names = main_repo_names(tree.root())?;
    let foreign = |label: &String| repo_of(label).is_some_and(|repo| !main_repo(repo, &names));
    let mut out = ForeignLabels::default();
    let builds = tree
        .build_files()
        .map_err(|error| path_problem(tree.root(), &error))?;
    for build in builds.iter() {
        let place = || Location::new(build.rel.as_str());
        let source = build.text.as_deref().map_err(|error| {
            DxError::infra(format!("cannot read {}: {error}", build.rel))
                .with_location(Some(place()))
        })?;
        let labels = build_labels(source).map_err(|error| {
            DxError::failure(format!("{}: {error}", build.rel))
                .with_location(Some(place().with_line(error.line())))
        })?;
        out.browsers.extend(labels.browsers);
        out.loads.extend(labels.loads.into_iter().filter(foreign));
        out.named.extend(labels.named.into_iter().filter(foreign));
    }
    Ok(out)
}
