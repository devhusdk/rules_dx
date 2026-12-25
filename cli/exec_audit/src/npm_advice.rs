use crate::audit_locks::{beside, lock_folder};
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::{DependencySetsError, PnpmLayout, pnpm_layout};
use dx_ecosystems::Ecosystem;
use dx_error::docs_url;
use std::collections::BTreeSet;
use std::path::Path;

const IMPORTED_LOCKS: [&str; 3] = ["npm-shrinkwrap.json", "package-lock.json", "yarn.lock"];

fn pnpm_lock(folder: &str) -> String {
    beside(folder, Ecosystem::Npm.lockfile())
}

pub(crate) fn checked_lock(
    workspace: &Path,
    path: &str,
    set_files: &BTreeSet<String>,
) -> Result<Option<String>, DependencySetsError> {
    let folder = lock_folder(path);
    let lock = pnpm_lock(folder);
    if set_files.contains(&lock) {
        return Ok(Some(lock));
    }
    if !set_files.contains(&beside(folder, Ecosystem::Npm.manifest_name())) {
        return Ok(None);
    }
    Ok(match pnpm_layout(workspace, folder)? {
        PnpmLayout::Member(root) => Some(pnpm_lock(&root)).filter(|own| set_files.contains(own)),
        PnpmLayout::Outside | PnpmLayout::Own => None,
    })
}

pub(crate) fn add_a_set(
    tree: &SourceTree,
    path: &str,
    set_files: &BTreeSet<String>,
) -> Result<String, DependencySetsError> {
    let (folder, flag) = match pnpm_layout(tree.root(), lock_folder(path))? {
        PnpmLayout::Member(root) => (root, ""),
        PnpmLayout::Outside => (lock_folder(path).to_owned(), " --ignore-workspace"),
        PnpmLayout::Own => (lock_folder(path).to_owned(), ""),
    };
    let place = if folder.is_empty() {
        "the workspace root"
    } else {
        &folder
    };
    let lock = pnpm_lock(&folder);
    let install = format!("run `pnpm install --lockfile-only{flag}` in {place}");
    if set_files.contains(&lock) {
        return Ok(install);
    }
    let has = |name: &str| tree.root().join(beside(&folder, name)).is_file();
    let step = if has(Ecosystem::Npm.lockfile()) {
        String::new()
    } else if IMPORTED_LOCKS.into_iter().any(has) {
        format!("run `pnpm import{flag}` in {place}, then ")
    } else {
        format!("{install}, then ")
    };
    let is_wired = match dx_adopt::wires_npm_folder(tree, &folder) {
        Ok(is_wired) => is_wired,
        Err(error) => return Ok(format!("fix this first: {error}")),
    };
    Ok(if is_wired {
        format!("{step}run `dx generate --apply`")
    } else {
        format!(
            "{step}add an npm set for {lock} to MODULE.bazel, see {}",
            docs_url!("cli/commands/dependency-sets")
        )
    })
}
