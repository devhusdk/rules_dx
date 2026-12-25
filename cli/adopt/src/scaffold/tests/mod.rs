mod ci_callers;
mod editor_extensions;
mod editor_settings;
mod init_files;
mod refresh;
mod symlinks;

use crate::AdoptError;
use crate::scaffold::Applied;
use crate::scaffold::apply::apply_scaffold;
use crate::scaffold::editor::LANGUAGE_EDITOR_EXTENSIONS;
use crate::scaffold::plan::{Deployments, plan_init_files_at};
use alloc::collections::BTreeSet;
use std::path::Path;

pub(super) const OLD_SHA_FOR_GITLAB: &str = "0123456789abcdef0123456789abcdef01234567";

pub(super) const OLD_SHA: &str = "0000000000000000000000000000000000000000";

pub(super) fn apply_init(
    root: &Path,
    module_name: &str,
    applied: &mut Applied,
) -> Result<(), AdoptError> {
    apply_scaffold(
        root,
        &plan_init_files_at(root, module_name, None, Deployments::InBuildFiles)?,
        applied,
    )
}

pub(super) fn all_families() -> BTreeSet<String> {
    LANGUAGE_EDITOR_EXTENSIONS
        .iter()
        .flat_map(|&(_, own)| own.iter().map(|ext| (*ext).to_owned()))
        .collect()
}

pub(super) fn tree(extensions: &[&str]) -> BTreeSet<String> {
    extensions.iter().map(|ext| (*ext).to_owned()).collect()
}
