use crate::audit_locks::{beside, lock_folder};
use dx_adopt::npm_hub_name;
use dx_ecosystems::Ecosystem;
use std::collections::BTreeSet;
use std::path::Path;

const IMPORTED_LOCKS: [&str; 3] = ["npm-shrinkwrap.json", "package-lock.json", "yarn.lock"];

pub(crate) fn is_checked_beside(path: &str, set_files: &BTreeSet<String>) -> bool {
    set_files.contains(&beside(lock_folder(path), Ecosystem::Npm.lockfile()))
}

pub(crate) fn add_a_set(workspace: &Path, path: &str) -> Option<String> {
    let hub = dx_families::hub(Ecosystem::Npm.name())?;
    let tag = hub.tag.as_deref()?;
    let lock = Ecosystem::Npm.lockfile();
    let folder = lock_folder(path);
    let has = |name: &str| workspace.join(beside(folder, name)).is_file();
    let place = if folder.is_empty() {
        "the workspace root"
    } else {
        folder
    };
    let step = if has(lock) {
        String::new()
    } else if IMPORTED_LOCKS.into_iter().any(has) {
        format!("run `pnpm import` in {place}, then ")
    } else {
        format!("run `pnpm install --lockfile-only` in {place}, then ")
    };
    Some(format!(
        "{step}add `{binding} = use_extension(\"{}\", \"{binding}\")` and `{binding}.{tag}(name = \"{}\", pnpm_lock = \"//{folder}:{lock}\")` to MODULE.bazel",
        hub.extension,
        npm_hub_name(hub, folder),
        binding = hub.ecosystem,
    ))
}
