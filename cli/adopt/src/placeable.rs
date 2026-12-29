use crate::AdoptError;
use crate::families::{Unread, is_program_name, owning_package, package_dirs, untracked_unread};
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
const PGP_ARMOR: &[u8] = b"-----BEGIN PGP ";

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Placeable {
    pub generated: Vec<String>,
    pub programs: Vec<String>,
    pub unread: Unread,
}

enum Named {
    Extensionless,
    Generated,
    Program,
}

fn named(path: &str, packages: &BTreeSet<&str>) -> Option<Named> {
    let name = base_name(path);
    let named = if dx_ecosystems::is_generated_source_name(name) {
        Named::Generated
    } else if is_program_name(name) {
        Named::Program
    } else if !name.contains('.') {
        Named::Extensionless
    } else {
        return None;
    };
    (!is_left_alone(path) && !is_in_dot_folder(path, owning_package(path, packages)))
        .then_some(named)
}

#[inline]
pub fn sources_by_name(files: &[String]) -> impl Iterator<Item = &String> {
    let packages = package_dirs(files);
    files.iter().filter(move |path| {
        matches!(
            named(path, &packages),
            Some(Named::Generated | Named::Program)
        )
    })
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
    let mut denied = Vec::new();
    for path in listing.files.iter().filter(|path| is_wanted(path)) {
        if !locks.contains(path)
            && let Some(kind) = named(path, &packages)
        {
            let is_program = matches!(kind, Named::Program);
            let files = if is_program {
                &mut found.programs
            } else {
                &mut found.generated
            };
            match is_source(tree.root(), path, is_program) {
                Ok(true) => files.push(path.clone()),
                Ok(false) => {}
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    denied.push((path, error));
                }
                Err(error) => return Err(unreadable(tree.root(), path, error)),
            }
        }
    }
    found.unread = untracked_unread(tree, denied)
        .map_err(|(path, error)| unreadable(tree.root(), path, error))?;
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

fn unreadable(root: &Path, rel: &str, source: io::Error) -> AdoptError {
    let path = root.join(rel);
    AdoptError::path_io(root, &PathIoError::Read { path, source })
}

fn is_source(root: &Path, rel: &str, is_program: bool) -> io::Result<bool> {
    let path = root.join(rel);
    if !if_exists(fs::symlink_metadata(&path))?.is_some_and(|found| found.is_file()) {
        return Ok(false);
    }
    let Some(head) = if_exists(shebang_line(&path))? else {
        return Ok(false);
    };
    if head.starts_with(PGP_ARMOR) {
        return Ok(false);
    }
    if is_program {
        return Ok(dx_families::is_qt_translation_file(&path)? == Some(false));
    }
    Ok(dx_ecosystems::is_generated_source_name(base_name(rel)) || starts_shell(&head))
}

fn shebang_line(path: &Path) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    let _read = File::open(path)?
        .take(SHEBANG_BYTES)
        .read_to_end(&mut head)?;
    Ok(head)
}
