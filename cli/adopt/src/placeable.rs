use crate::AdoptError;
use crate::families::{owning_package, package_dirs};
use crate::module_deps::{is_rules_dx_root, rules_dx_repo};
use crate::source_tree::SourceTree;
use alloc::collections::BTreeSet;
use quality_preflight::shell_preflight::starts_shell;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::Path;

const SHEBANG_BYTES: u64 = 4096;

#[inline]
pub fn placeable_files(
    tree: &SourceTree,
    is_wanted: &dyn Fn(&str, &str) -> bool,
) -> Result<Vec<String>, AdoptError> {
    let listing = tree
        .listing()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))?;
    let packages = package_dirs(&listing.files);
    let locks: BTreeSet<String> = match tree.dependency_sets() {
        Ok(Some(registry)) => registry
            .sets
            .iter()
            .flat_map(|set| set.locks.iter().cloned())
            .collect(),
        Ok(None) | Err(_) => BTreeSet::new(),
    };
    Ok(listing
        .files
        .iter()
        .filter(|path| {
            let name = base_name(path);
            let has_kind = dx_ecosystems::is_generated_source_name(name) || !name.contains('.');
            has_kind
                && !is_left_alone(path)
                && !locks.contains(*path)
                && is_wanted(path, &label_of(path, &packages))
                && is_source(&tree.root().join(path), name)
        })
        .cloned()
        .collect())
}

#[inline]
pub fn root_loads_rules_dx(tree: &SourceTree) -> Result<bool, AdoptError> {
    let root = tree.root();
    if is_rules_dx_root(root) {
        return Ok(true);
    }
    let from = format!("@{}//", rules_dx_repo(root)?);
    let builds = tree
        .build_files()
        .map_err(|error| AdoptError::path_io(root, &error))?;
    Ok(builds
        .iter()
        .filter(|build| !build.rel.contains('/'))
        .filter_map(|build| dx_module_bazel::load_labels(build.text.as_deref().ok()?).ok())
        .flatten()
        .any(|label| label.starts_with(&from)))
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn label_of(path: &str, packages: &BTreeSet<&str>) -> String {
    let package = owning_package(path, packages);
    let name = path
        .strip_prefix(package)
        .map_or(path, |rest| rest.trim_start_matches('/'));
    format!("//{package}:{name}")
}

fn is_left_alone(path: &str) -> bool {
    let name = base_name(path);
    let ends_in = |wanted: &str| {
        Path::new(path)
            .extension()
            .is_some_and(|extension| extension == wanted)
    };
    (path.starts_with("paket.") && ends_in("bzl"))
        || ends_in("lock")
        || name.contains(".local.")
        || dx_ecosystems::lock_files()
            .iter()
            .any(|pattern| dx_ecosystems::name_matches(pattern, name))
}

fn is_source(path: &Path, name: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|found| found.is_file())
        && (dx_ecosystems::is_generated_source_name(name)
            || shebang_line(path).is_ok_and(|head| starts_shell(&head)))
}

fn shebang_line(path: &Path) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    let _read = File::open(path)?
        .take(SHEBANG_BYTES)
        .read_to_end(&mut head)?;
    Ok(head)
}
