use super::MODULE_BAZEL;
use super::discovery::{cargo_manifests, subdirs};
use super::file_checks::{in_dir, read_failed, read_or};
use super::lock_files::cargo_lock;
use super::types::{DependencySetsError, ResolvedSet};
use crate::includes::read_include;
use crate::lock_hubs::{pinned_by_rules_jvm_external, root_match};
use core::iter;
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Ecosystem;
use dx_error::{DxError, Location};
use dx_families::Hub;
use dx_module_bazel::{CargoHub, ModuleFile};
use std::fs;
use std::path::Path;

const MAVEN_SIGNATURES: [&str; 2] = ["__INPUT_ARTIFACTS_HASH", "__RESOLVED_ARTIFACTS_HASH"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MavenHub {
    lock: String,
    policy: dx_module_bazel::RepinPolicy,
}

#[inline]
pub fn cargo_fetch_repository(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<Option<String>, DependencySetsError> {
    let module =
        if_exists(fs::metadata(workspace.join(MODULE_BAZEL))).map_err(read_failed(MODULE_BAZEL))?;
    if module.is_none() {
        return Ok(None);
    }
    Ok(cargo_hub(workspace, set)?.ok())
}

pub(super) fn load_modules(
    workspace: &Path,
    refused: &dyn Fn(DxError) -> DependencySetsError,
) -> Result<Vec<ModuleFile>, DependencySetsError> {
    let root = fs::read_to_string(workspace.join(MODULE_BAZEL)).map_err(read_or(
        MODULE_BAZEL,
        |error| {
            refused(
                DxError::failure(format!("cannot read {MODULE_BAZEL}: {error}"))
                    .with_location(Some(Location::new(MODULE_BAZEL))),
            )
        },
    ))?;
    let include = |label: &str| {
        read_include(workspace, label, refused, &|rel, error| {
            read_failed(rel)(error)
        })
    };
    dx_module_bazel::load_with_includes(&root, &include).map_err(|error| error.into_error(refused))
}

pub(super) fn check_cargo_hub(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<String, DependencySetsError> {
    cargo_hub(workspace, set)?
}

fn unsupported_cargo_hub(set: &ResolvedSet, detail: DxError) -> DependencySetsError {
    DependencySetsError::UnsupportedCargoHub {
        detail,
        name: set.name.clone(),
        repository: set.repository.clone().unwrap_or_default(),
    }
}

type HubFit = Result<String, DependencySetsError>;

fn cargo_hub(workspace: &Path, set: &ResolvedSet) -> Result<HubFit, DependencySetsError> {
    let refused = |detail: DxError| unsupported_cargo_hub(set, detail);
    let modules = load_modules(workspace, &refused)?;
    let mut hubs = Vec::new();
    for (index, module) in modules.iter().enumerate() {
        let found = module
            .cargo_hubs()
            .map_err(|error| refused(DxError::failure(error.to_string())))?;
        hubs.extend(
            found
                .into_iter()
                .filter(|hub| Some(hub.name) == set.repository.as_deref())
                .map(|hub| (index, hub)),
        );
    }
    let (visible, cargo_toml) = match declared_cargo_hub(set, &modules, &hubs) {
        Ok(declared) => declared,
        Err(misfit) => return Ok(Err(misfit)),
    };
    let read = |rel: &str| fs::read_to_string(workspace.join(rel));
    let hub_manifests = cargo_manifests(&cargo_toml, &read, &subdirs(workspace))?;
    let stray = set
        .manifests
        .iter()
        .find(|manifest| !hub_manifests.contains(*manifest));
    Ok(stray.map_or(Ok(visible), |manifest| {
        Err(refused(DxError::failure(format!(
            "{manifest} is not a member of crate.from_cargo({:?}) cargo_toml",
            set.repository.as_deref().unwrap_or_default()
        ))))
    }))
}

fn declared_cargo_hub(
    set: &ResolvedSet,
    modules: &[ModuleFile],
    hubs: &[(usize, CargoHub<'_>)],
) -> Result<(String, String), DependencySetsError> {
    let repository = set.repository.as_deref().unwrap_or_default();
    let unsupported = |detail: String| unsupported_cargo_hub(set, DxError::failure(detail));
    let entry = match (hubs.first(), hubs.len()) {
        (None, _) => {
            return Err(unsupported(format!(
                "no crate.from_cargo(name = {repository:?}) tag in {MODULE_BAZEL}"
            )));
        }
        (Some(only), 1) => only,
        _ => {
            return Err(unsupported(format!(
                "{} crate.from_cargo tags are named {repository:?}",
                hubs.len()
            )));
        }
    };
    let (index, hub) = (&entry.0, &entry.1);
    let visible = modules
        .get(*index)
        .into_iter()
        .chain(
            modules
                .iter()
                .enumerate()
                .filter(|pair| pair.0 != *index)
                .map(|(_, module)| module),
        )
        .find_map(|module| module.cargo_apparent(hub))
        .ok_or_else(|| {
            unsupported(format!(
                "{MODULE_BAZEL} must list {repository:?} in use_repo of the crate extension"
            ))
        })?;
    let label = hub.cargo_lock.ok_or_else(|| {
        unsupported("the crate.from_cargo tag needs a literal cargo_lock".to_owned())
    })?;
    let declared = dx_module_bazel::label_path(label).map_err(unsupported)?;
    if declared != in_dir(&set.dir, cargo_lock()?) {
        return Err(unsupported(format!(
            "cargo_lock {label} is not the set's {} (want {declared})",
            in_dir(&set.dir, cargo_lock()?)
        )));
    }
    let cargo_toml = hub.cargo_toml.ok_or_else(|| {
        unsupported("the crate.from_cargo tag needs a literal cargo_toml".to_owned())
    })?;
    let cargo_toml = dx_module_bazel::label_path(cargo_toml).map_err(unsupported)?;
    Ok((visible.to_owned(), cargo_toml))
}

#[must_use]
#[inline]
pub fn maven_resolver_set(workspace: &Path, set: &ResolvedSet) -> bool {
    let catalog = dx_families::hub(Ecosystem::Maven.name()).map(|hub| hub.manifest.as_str());
    set.ecosystem == Ecosystem::Maven
        && set.manifests.first().is_some_and(|manifest| {
            Path::new(manifest)
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| Some(name) == catalog)
                && workspace.join(manifest).is_file()
        })
        && !pinned_by_rules_jvm_external(workspace, &set.locks)
}

#[inline]
pub fn flutter_pub_set(
    workspace: &Path,
    ecosystem: Ecosystem,
    manifests: &[String],
) -> Result<bool, DependencySetsError> {
    let Some(manifest) = manifests.first().filter(|_| ecosystem == Ecosystem::Pub) else {
        return Ok(false);
    };
    flutter_pubspec(workspace, manifest)
}

fn flutter_pubspec(workspace: &Path, manifest: &str) -> Result<bool, DependencySetsError> {
    let pubspec =
        if_exists(fs::read_to_string(workspace.join(manifest))).map_err(read_failed(manifest))?;
    Ok(pubspec.is_some_and(|text| text.lines().any(|line| line.trim() == "sdk: flutter")))
}

#[inline]
pub fn resolver_applies(
    workspace: &Path,
    hub: &Hub,
    dir: &str,
) -> Result<bool, DependencySetsError> {
    let manifest = in_dir(dir, &hub.manifest);
    let found = root_match(&workspace.join(dir), &hub.manifest).map_err(read_failed(&manifest))?;
    if found.is_none() {
        return Ok(false);
    }
    Ok(hub.ecosystem != "pub" || !flutter_pubspec(workspace, &manifest)?)
}

pub(crate) fn has_inputs(
    workspace: &Path,
    hub: &Hub,
    dir: &str,
) -> Result<bool, DependencySetsError> {
    for pattern in iter::once(&hub.manifest).chain(&hub.sources) {
        let found = root_match(&workspace.join(dir), pattern)
            .map_err(read_failed(&in_dir(dir, pattern)))?;
        if found.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn check_maven_hub(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<MavenHub, DependencySetsError> {
    let repository = set.repository.clone().unwrap_or_default();
    let refused = |detail: DxError| DependencySetsError::UnsupportedMavenHub {
        detail,
        name: set.name.clone(),
        repository: repository.clone(),
    };
    let unsupported = |detail: String| refused(DxError::failure(detail));
    let modules = load_modules(workspace, &refused)?;
    let mut found = Vec::new();
    let mut used = false;
    for module in &modules {
        let installs = module
            .maven_installs()
            .map_err(|error| unsupported(error.to_string()))?;
        for install in installs {
            if install.name == repository {
                found.push((
                    install.lock_file.map(str::to_owned),
                    install.fail_if_repin_required,
                ));
            }
        }
        used |= module.calls_named("use_repo").any(|call| {
            call.positional.iter().skip(1).any(|value| {
                matches!(value, dx_module_bazel::Value::Str(literal) if literal.value == repository)
            })
        });
    }
    let (lock_file, policy) = match (found.first(), found.len()) {
        (None, _) => {
            return Err(unsupported(format!(
                "no maven.install(name = {repository:?}) tag in {MODULE_BAZEL}"
            )));
        }
        (Some(only), 1) => only.clone(),
        _ => {
            return Err(unsupported(format!(
                "{} maven.install tags are named {repository:?}",
                found.len()
            )));
        }
    };
    if !used {
        return Err(unsupported(format!(
            "{MODULE_BAZEL} must list {repository:?} in use_repo without renaming it"
        )));
    }
    let label = lock_file
        .ok_or_else(|| unsupported("the maven.install tag needs a literal lock_file".to_owned()))?;
    let lock = dx_module_bazel::label_path(&label).map_err(unsupported)?;
    if !set.locks.contains(&lock) {
        return Err(unsupported(format!(
            "lock_file {label} is not listed in the set's locks (want {lock})"
        )));
    }
    if !workspace.join(&lock).is_file() {
        return Err(unsupported(format!(
            "{lock} does not exist; create an empty file before the first update"
        )));
    }
    Ok(MavenHub { lock, policy })
}

#[inline]
pub fn check_lock_ready(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    match set.ecosystem {
        Ecosystem::Maven if maven_resolver_set(workspace, set) => Ok(()),
        Ecosystem::Maven => {
            let hub = check_maven_hub(workspace, set)?;
            let unsupported =
                |detail: String, file: Option<&str>| DependencySetsError::UnsupportedMavenHub {
                    detail: DxError::failure(detail).with_location(file.map(Location::new)),
                    name: set.name.clone(),
                    repository: set.repository.clone().unwrap_or_default(),
                };
            match hub.policy {
                dx_module_bazel::RepinPolicy::Unset | dx_module_bazel::RepinPolicy::True => {}
                dx_module_bazel::RepinPolicy::False | dx_module_bazel::RepinPolicy::Computed => {
                    return Err(unsupported(
                        "fail_if_repin_required must stay true so a stale lock fails the check"
                            .to_owned(),
                        None,
                    ));
                }
            }
            let text = fs::read_to_string(workspace.join(&hub.lock)).map_err(read_or(
                &hub.lock,
                |error| {
                    unsupported(
                        format!("cannot read {}: {error}", hub.lock),
                        Some(&hub.lock),
                    )
                },
            ))?;
            let signed = if text.trim().is_empty() {
                false
            } else {
                serde_json::from_str::<serde_json::Value>(&text)
                    .map_err(|error| DependencySetsError::UnsupportedMavenHub {
                        detail: DxError::failure(format!("cannot parse {}: {error}", hub.lock))
                            .with_location(Some(
                                Location::new(&hub.lock).with_line(Some(error.line())),
                            )),
                        name: set.name.clone(),
                        repository: set.repository.clone().unwrap_or_default(),
                    })?
                    .as_object()
                    .is_some_and(|lock| MAVEN_SIGNATURES.iter().all(|key| lock.contains_key(*key)))
            };
            if !signed {
                return Err(unsupported(
                    format!(
                        "{} has no {} signatures; run dx update --apply first",
                        hub.lock,
                        MAVEN_SIGNATURES.join(" and ")
                    ),
                    Some(&hub.lock),
                ));
            }
            Ok(())
        }
        Ecosystem::Uv
        | Ecosystem::Npm
        | Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Cargo
        | Ecosystem::Nuget
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => Ok(()),
    }
}
