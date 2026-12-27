use crate::AdoptError;
use crate::families::{is_program_name, owning_package, package_dirs};
use crate::lock_hubs::sets_refused;
use crate::module_deps::{is_rules_dx_root, rules_dx_repo};
use crate::source_tree::{Listing, SourceTree};
use crate::user_patches;
use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use dx_atomic_fs::path_io::{PathIoError, if_exists};
use quality_preflight::shell_preflight::starts_shell;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::Path;

const SHEBANG_BYTES: u64 = 4096;

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Placeable {
    pub generated: Vec<String>,
    pub programs: Vec<String>,
}

#[inline]
pub fn placeable_files(
    tree: &SourceTree,
    is_wanted: &dyn Fn(&str) -> bool,
) -> Result<Placeable, AdoptError> {
    let listing = listing(tree)?;
    let registry = tree
        .dependency_sets()
        .map_err(|error| sets_refused(&error))?;
    let locks: BTreeSet<&String> = registry
        .iter()
        .flat_map(|found| &found.sets)
        .flat_map(|set| &set.locks)
        .collect();
    let packages = package_dirs(&listing.files);
    let mut found = Placeable::default();
    for path in &listing.files {
        let name = base_name(path);
        let is_program = !dx_ecosystems::is_generated_source_name(name) && is_program_name(name);
        let has_kind = dx_ecosystems::is_generated_source_name(name) || !name.contains('.');
        if (has_kind || is_program)
            && !is_left_alone(path)
            && !is_in_dot_folder(path, owning_package(path, &packages))
            && !locks.contains(path)
            && is_wanted(path)
            && is_source(tree.root(), path, is_program)?
        {
            let files = if is_program {
                &mut found.programs
            } else {
                &mut found.generated
            };
            files.push(path.clone());
        }
    }
    Ok(found)
}

#[inline]
pub fn holder_packages(
    tree: &SourceTree,
    files: &[String],
) -> Result<BTreeSet<String>, AdoptError> {
    let listing = listing(tree)?;
    let dirs = package_dirs(&listing.files);
    let mut labels = BTreeSet::new();
    let mut packages = BTreeSet::new();
    for path in files {
        let package = owning_package(path, &dirs);
        let name = path
            .strip_prefix(package)
            .map_or(path.as_str(), |rest| rest.trim_start_matches('/'));
        labels.extend([format!("//{package}:{name}")]);
        packages.extend([package.to_owned()]);
    }
    let builds = tree
        .build_files()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))?;
    for build in builds.iter() {
        let names_a_file = build.text.as_deref().is_ok_and(|text| {
            text.split(['"', '\''])
                .filter_map(|word| word.get(word.find("//")?..))
                .any(|label| labels.contains(label))
        });
        if names_a_file {
            let dir = build.rel.rsplit_once('/').map_or("", |(dir, _)| dir);
            packages.extend([dir.to_owned()]);
        }
    }
    Ok(packages)
}

fn listing(tree: &SourceTree) -> Result<Arc<Listing>, AdoptError> {
    tree.listing()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))
}

#[inline]
pub fn root_loads_rules_dx(tree: &SourceTree) -> Result<bool, AdoptError> {
    let root = tree.root();
    if is_rules_dx_root(root)? {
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

fn is_in_dot_folder(path: &str, package: &str) -> bool {
    path.strip_prefix(package)
        .and_then(|below| below.rsplit_once('/'))
        .is_some_and(|(folders, _)| {
            folders
                .split('/')
                .any(|folder| folder.starts_with('.') && folder != ".github")
        })
}

fn is_left_alone(path: &str) -> bool {
    let name = base_name(path);
    let ends_in = |wanted: &str| {
        Path::new(path)
            .extension()
            .is_some_and(|extension| extension == wanted)
    };
    Path::new(path).starts_with(user_patches::DIR)
        || ends_in("lock")
        || name.contains(".local.")
        || dx_ecosystems::lock_files()
            .iter()
            .any(|pattern| dx_ecosystems::name_matches(pattern, name))
}

fn is_source(root: &Path, rel: &str, is_program: bool) -> Result<bool, AdoptError> {
    let path = root.join(rel);
    let looked = if_exists(fs::symlink_metadata(&path)).and_then(|found| {
        if !found.is_some_and(|found| found.is_file()) {
            return Ok(false);
        }
        if is_program {
            return Ok(dx_families::is_qt_translation_file(&path)? == Some(false));
        }
        if dx_ecosystems::is_generated_source_name(base_name(rel)) {
            return Ok(true);
        }
        Ok(if_exists(shebang_line(&path))?.is_some_and(|head| starts_shell(&head)))
    });
    looked.map_err(|source| AdoptError::path_io(root, &PathIoError::Read { path, source }))
}

fn shebang_line(path: &Path) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    let _read = File::open(path)?
        .take(SHEBANG_BYTES)
        .read_to_end(&mut head)?;
    Ok(head)
}
