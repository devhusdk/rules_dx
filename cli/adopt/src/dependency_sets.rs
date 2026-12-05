use core::iter;
use core::slice;
use dx_module_bazel::identity;
use dx_path::workspace;
use std::fs;
use std::io::ErrorKind;
use std::path::Component;
use std::path::PathBuf;
extern crate alloc;
use crate::AdoptError;
use crate::lock_hubs::{lock_of, manifest_of, pinned_by_rules_jvm_external, state_of};
use alloc::collections::{BTreeMap, BTreeSet};
pub use dx_ecosystems::{Ecosystem, SUPPORTED_ECOSYSTEMS};
use std::path::Path;

/// Module bazel.
pub const MODULE_BAZEL: &str = "MODULE.bazel";

/// Rebar config.
pub const REBAR_CONFIG: &str = "rebar.config";

/// Rebar lock.
pub const REBAR_LOCK: &str = "rebar.lock";

/// Stack lock.
pub const STACK_LOCK: &str = "stack.yaml.lock";

/// Yarn lock.
pub const YARN_LOCK: &str = "yarn.lock";

/// Npm lock.
pub const NPM_LOCK: &str = "package-lock.json";

/// Pnpm workspace.
pub const PNPM_WORKSPACE: &str = "pnpm-workspace.yaml";

const UV_PROJECT_KEYS: &[&str] = &[
    "conflicts",
    "constraint-dependencies",
    "default-groups",
    "dev-dependencies",
    "managed",
    "override-dependencies",
    "package",
    "sources",
    "workspace",
];

const BAZEL_PACKAGE_CHARSET: &str = "bazel module names use [A-Za-z0-9_.-] only";

const CPAN_PACKAGE_CHARSET: &str = "cpan module names are words joined by '::'";

const UV_PACKAGE_CHARSET: &str = "uv package names use [A-Za-z0-9_.-] only";

const RUBY_PACKAGE_CHARSET: &str = "gem names use [A-Za-z0-9_.-] only";

const LUAROCKS_PACKAGE_CHARSET: &str = "LuaRocks rock names use [A-Za-z0-9_.-] only";

const POWERSHELL_PACKAGE_CHARSET: &str = "PowerShell module names use [A-Za-z0-9_.-] only";

const CARGO_PACKAGE_CHARSET: &str = "crate names start alphanumerically and use [A-Za-z0-9_-] only";

const MAVEN_PACKAGE_CHARSET: &str = "maven packages are group:artifact with [A-Za-z0-9_.-] parts";

const NUGET_PACKAGE_CHARSET: &str = "nuget package ids use [A-Za-z0-9._-] only";

const NPM_PACKAGE_CHARSET: &str =
    "npm package names are [@scope/]name with lowercase [a-z0-9._-] parts";

const MAVEN_SIGNATURES: [&str; 2] = ["__INPUT_ARTIFACTS_HASH", "__RESOLVED_ARTIFACTS_HASH"];

/// Dependency set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DependencySet {
    /// Ecosystem.
    pub ecosystem: Ecosystem,
    /// Locks.
    pub locks: Vec<String>,
    /// Manifests.
    pub manifests: Vec<String>,
    /// Name.
    pub name: String,
    /// Repository.
    pub repository: Option<String>,
    /// Scopes.
    pub scopes: Vec<String>,
}

/// Registry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Registry {
    /// Sets.
    pub sets: Vec<DependencySet>,
}

impl Registry {
    /// Find.
    #[must_use]
    #[inline]
    pub fn find(&self, name: &str) -> Option<&DependencySet> {
        self.sets.iter().find(|set| set.name == name)
    }

    /// Name list.
    #[must_use]
    #[inline]
    pub fn name_list(&self) -> String {
        self.names().join(", ")
    }

    /// Names.
    #[must_use]
    #[inline]
    pub fn names(&self) -> Vec<&str> {
        self.sets.iter().map(|set| set.name.as_str()).collect()
    }
}

/// Selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Selection {
    /// Full.
    Full,
    /// Packages.
    Packages(Vec<String>),
}

/// Resolved set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedSet {
    /// Dir.
    pub dir: String,
    /// Ecosystem.
    pub ecosystem: Ecosystem,
    /// Locks.
    pub locks: Vec<String>,
    /// Manifests.
    pub manifests: Vec<String>,
    /// Name.
    pub name: String,
    /// Repository.
    pub repository: Option<String>,
}

impl ResolvedSet {
    /// Of.
    #[must_use]
    #[inline]
    pub fn of(set: &DependencySet) -> Self {
        Self {
            dir: manifest_dir(&set.manifests),
            ecosystem: set.ecosystem,
            locks: set.locks.clone(),
            manifests: set.manifests.clone(),
            name: set.name.clone(),
            repository: set.repository.clone(),
        }
    }
}

/// Errors from reading and validating dependency sets.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DependencySetsError {
    /// Conflicting ownership.
    #[error("invalid {MODULE_BAZEL}: {path:?} is owned by dependency sets {names}")]
    ConflictingOwnership {
        /// Known names.
        names: String,
        /// Path involved.
        path: String,
    },
    /// Duplicate name.
    #[error("invalid {MODULE_BAZEL}: duplicate dependency set name {name:?}")]
    DuplicateName {
        /// Dependency set name.
        name: String,
    },
    /// Escaping path.
    #[error(
        "invalid {MODULE_BAZEL}: dependency set {name:?} owns path {path:?} which escapes the workspace"
    )]
    EscapingPath {
        /// Dependency set name.
        name: String,
        /// Path involved.
        path: String,
    },
    /// Hubs.
    #[error("{detail}")]
    Hubs {
        /// Failure detail.
        detail: String,
    },
    /// Invalid manifest.
    #[error(
        "invalid {MODULE_BAZEL}: dependency set {name:?} manifest {path:?} must be named {want} for ecosystem {ecosystem}"
    )]
    InvalidManifest {
        /// Ecosystem name.
        ecosystem: &'static str,
        /// Dependency set name.
        name: String,
        /// Path involved.
        path: String,
        /// Expected file name.
        want: &'static str,
    },
    /// Invalid name.
    #[error(
        "invalid {MODULE_BAZEL}: dependency set name {name:?} must start alphanumerically and use [A-Za-z0-9_.-] only"
    )]
    InvalidName {
        /// Dependency set name.
        name: String,
    },
    /// Invalid package.
    #[error("invalid package {package:?} for set {set}: {reason}")]
    InvalidPackage {
        /// Package name.
        package: String,
        /// Why it was rejected.
        reason: &'static str,
        /// Set name.
        set: String,
    },
    /// Invalid repository.
    #[error(
        "invalid {MODULE_BAZEL}: dependency set {name:?} repository {repository:?} must start with a letter and use [A-Za-z0-9_.-] only"
    )]
    InvalidRepository {
        /// Dependency set name.
        name: String,
        /// Repository name.
        repository: String,
    },
    /// Invalid toml.
    #[error("invalid {rel}: {detail}")]
    InvalidToml {
        /// Failure detail.
        detail: String,
        /// Declaring file.
        rel: String,
    },
    /// Missing file.
    #[error("dependency set {name:?} is missing {path} (declared in {rel})")]
    MissingFile {
        /// Dependency set name.
        name: String,
        /// Path involved.
        path: String,
        /// Declaring file.
        rel: String,
    },
    /// Missing pinned lock.
    #[error(
        "dependency set {name:?} must declare {path} in locks; dx reads the {ecosystem} lock beside its manifest"
    )]
    MissingPinnedLock {
        /// Ecosystem name.
        ecosystem: &'static str,
        /// Dependency set name.
        name: String,
        /// Path involved.
        path: String,
    },
    /// Module.
    #[error("cannot read dependency sets from {MODULE_BAZEL}: {detail}")]
    Module {
        /// Failure detail.
        detail: String,
    },
    /// No owning set.
    #[error(
        "no owning dependency set for {scope:?} (non-dependency paths are out of dependency-set scope; sets: {names})"
    )]
    NoOwningSet {
        /// Known names.
        names: String,
        /// Scope given.
        scope: String,
    },
    /// Not utf8.
    #[error("could not read {rel}: not valid UTF-8 ({detail})")]
    NotUtf8 {
        /// Failure detail.
        detail: String,
        /// Declaring file.
        rel: String,
    },
    /// Outside workspace.
    #[error("dependency set {name:?} path {path} leaves the workspace (declared in {rel})")]
    OutsideWorkspace {
        /// Dependency set name.
        name: String,
        /// Path involved.
        path: String,
        /// Declaring file.
        rel: String,
    },
    /// Read.
    #[error("could not read {rel}: {detail}")]
    Read {
        /// Failure detail.
        detail: String,
        /// Declaring file.
        rel: String,
    },
    /// Stale cabal lock.
    #[error("dependency set {name:?} has a stale {lock}: {detail}; run the cabal lock step")]
    StaleCabalLock {
        /// Failure detail.
        detail: String,
        /// Lock file.
        lock: String,
        /// Dependency set name.
        name: String,
    },
    /// Stale cpan lock.
    #[error("dependency set {name:?} has a stale {lock}: {detail}; run the cpan lock step")]
    StaleCpanLock {
        /// Failure detail.
        detail: String,
        /// Lock file.
        lock: String,
        /// Dependency set name.
        name: String,
    },
    /// Stale julia lock.
    #[error(
        "dependency set {name:?} has a stale {lock}: {detail}; regenerate the Julia state and lock together"
    )]
    StaleJuliaLock {
        /// Failure detail.
        detail: String,
        /// Lock file.
        lock: String,
        /// Dependency set name.
        name: String,
    },
    /// Unknown selector.
    #[error(
        "unknown dependency set or scope {selector:?}; expected {names}, set:package, or a workspace path"
    )]
    UnknownSelector {
        /// Known names.
        names: String,
        /// Selector given.
        selector: String,
    },
    /// Unsupported cargo hub.
    #[error("dependency set {name:?} cannot resolve cargo hub {repository:?}: {detail}")]
    UnsupportedCargoHub {
        /// Failure detail.
        detail: String,
        /// Dependency set name.
        name: String,
        /// Repository name.
        repository: String,
    },
    /// Unsupported go layout.
    #[error("dependency set {name:?} cannot run go mod download: {detail}")]
    UnsupportedGoLayout {
        /// Failure detail.
        detail: String,
        /// Dependency set name.
        name: String,
    },
    /// Unsupported maven hub.
    #[error("dependency set {name:?} cannot resolve maven hub {repository:?}: {detail}")]
    UnsupportedMavenHub {
        /// Failure detail.
        detail: String,
        /// Dependency set name.
        name: String,
        /// Repository name.
        repository: String,
    },
    /// Unsupported npm layout.
    #[error("dependency set {name:?} cannot run pnpm in {dir}: {detail}")]
    UnsupportedNpmLayout {
        /// Failure detail.
        detail: String,
        /// Directory.
        dir: String,
        /// Dependency set name.
        name: String,
    },
    /// Unsupported settings.
    #[error(
        "dependency set {name:?} relies on uv settings dx does not apply: {detail}; keep resolver settings out of uv.toml and [tool.uv]"
    )]
    UnsupportedSettings {
        /// Failure detail.
        detail: String,
        /// Dependency set name.
        name: String,
    },
}

/// Resolved target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedTarget {
    /// Request.
    pub request: Selection,
    /// Set.
    pub set: ResolvedSet,
}

enum ParsedSelector<'src> {
    Package(&'src str, String),
    Scope(Vec<&'src str>),
    Set(&'src str),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MavenHub {
    lock: String,
    policy: dx_module_bazel::RepinPolicy,
}

/// Npm backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NpmBackend {
    /// Npm.
    Npm,
    /// Pnpm.
    Pnpm,
    /// Yarn.
    Yarn,
}

/// Hex backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HexBackend {
    /// Mix.
    Mix,
    /// Rebar3.
    Rebar3,
}

impl From<AdoptError> for DependencySetsError {
    #[inline]
    fn from(error: AdoptError) -> Self {
        Self::Hubs {
            detail: error.to_string(),
        }
    }
}

/// Cargo lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn cargo_lock() -> Result<&'static str, AdoptError> {
    lock_of("cargo")
}

/// Cpanfile snapshot.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn cpanfile_snapshot() -> Result<&'static str, AdoptError> {
    state_of("cpan")
}

/// Gemfile lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn gemfile_lock() -> Result<&'static str, AdoptError> {
    state_of("ruby")
}

/// Mix lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn mix_lock() -> Result<&'static str, AdoptError> {
    lock_of("hex")
}

/// Julia manifest.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn julia_manifest() -> Result<&'static str, AdoptError> {
    state_of("julia")
}

/// Dub selections.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn dub_selections() -> Result<&'static str, AdoptError> {
    state_of("dub")
}

fn dub_manifests() -> Result<impl Iterator<Item = &'static str>, AdoptError> {
    Ok(iter::once(manifest_of("dub")?)
        .chain(Ecosystem::Dub.alt_manifests().iter().map(String::as_str)))
}

/// Luarocks lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn luarocks_lock() -> Result<&'static str, AdoptError> {
    lock_of("luarocks")
}

/// Composer lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn composer_lock() -> Result<&'static str, AdoptError> {
    state_of("composer")
}

/// Package resolved.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn package_resolved() -> Result<&'static str, AdoptError> {
    state_of("swiftpm")
}

/// Cabal freeze.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn cabal_freeze() -> Result<&'static str, AdoptError> {
    state_of("cabal")
}

/// Paket lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn paket_lock() -> Result<&'static str, AdoptError> {
    state_of("nuget")
}

/// Load.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn load(workspace: &Path) -> Result<Option<Registry>, DependencySetsError> {
    let root = match fs::read_to_string(workspace.join(MODULE_BAZEL)) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(DependencySetsError::Read {
                detail: error.to_string(),
                rel: MODULE_BAZEL.to_owned(),
            });
        }
        Ok(text) => text,
    };
    discover(&root, &|rel: &str| {
        fs::read_to_string(workspace.join(rel)).map_err(|error| format!("{rel}: {error}"))
    })
}

/// Discover.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn discover(
    root: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Option<Registry>, DependencySetsError> {
    let module_error = |detail: String| DependencySetsError::Module { detail };
    let read_include = |label: &str| read(&dx_module_bazel::include_rel("", label)?);
    let modules = dx_module_bazel::load_with_includes(root, &read_include)
        .map_err(|error| module_error(error.to_string()))?;
    let mut sets = Vec::new();
    for module in &modules {
        module_sets(module, read, &mut sets)?;
    }
    if sets.is_empty() {
        return Ok(None);
    }
    check_conflicts(&sets)?;
    sets.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Some(Registry { sets }))
}

fn module_sets(
    module: &dx_module_bazel::ModuleFile,
    read: &dyn Fn(&str) -> Result<String, String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    cargo_maven_sets(module, sets)?;
    npm_uv_go_ruby_sets(module, sets)?;
    cpan_pub_hex_composer_sets(module, sets)?;
    fpm_dub_zig_luarocks_sets(module, read, sets)?;
    opam_cabal_ansible_bicep_sets(module, read, sets)?;
    julia_swiftpm_nuget_sets(module, sets)
}

const fn module_failure(detail: String) -> DependencySetsError {
    DependencySetsError::Module { detail }
}

fn cargo_maven_sets(
    module: &dx_module_bazel::ModuleFile,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for cargo in module.cargo_hubs().map_err(hub)? {
        let Some(cargo_lock_label) = cargo.cargo_lockfile else {
            continue;
        };
        let cargo_lock = path(cargo_lock_label)?;
        let lock_dir = manifest_dir(slice::from_ref(&cargo_lock));
        let mut manifests = cargo
            .manifests
            .iter()
            .map(|manifest| path(&manifest.value))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(at) = manifests
            .iter()
            .position(|manifest| manifest_dir(slice::from_ref(manifest)) == lock_dir)
        {
            let first = manifests.remove(at);
            manifests.insert(0, first);
        }
        let mut locks = vec![cargo_lock];
        if let Some(lockfile) = cargo.lockfile {
            locks.push(path(lockfile)?);
        }
        sets.push(hub_set(cargo.name, Ecosystem::Cargo, manifests, locks)?);
    }
    let from_tomls = module.maven_from_tomls();
    for install in module.maven_installs().map_err(hub)? {
        let Some(lock_label) = install.lock_file else {
            continue;
        };
        let lock = path(lock_label)?;
        let manifest = match from_tomls.iter().find(|entry| entry.0 == install.name) {
            Some(entry) => path(entry.1)?,
            None => MODULE_BAZEL.to_owned(),
        };
        sets.push(hub_set(
            install.name,
            Ecosystem::Maven,
            vec![manifest],
            vec![lock],
        )?);
    }
    Ok(())
}

fn npm_uv_go_ruby_sets(
    module: &dx_module_bazel::ModuleFile,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for npm in module.npm_translate_locks().map_err(hub)? {
        let Some(lock_label) = npm.pnpm_lock else {
            continue;
        };
        let lock = path(lock_label)?;
        let manifest = beside(&lock, manifest_of("npm")?);
        sets.push(hub_set(
            npm.name,
            Ecosystem::Npm,
            vec![manifest],
            vec![lock],
        )?);
    }
    for project in module.uv_projects().map_err(hub)? {
        let manifest = path(project.pyproject)?;
        let dir = manifest_dir(slice::from_ref(&manifest));
        let name = match dir.rsplit('/').next() {
            Some(".") | None => project.hub_name.to_owned(),
            Some(base) => format!("{}-{base}", project.hub_name),
        };
        sets.push(hub_set(
            &name,
            Ecosystem::Uv,
            vec![manifest],
            vec![path(project.lock)?],
        )?);
    }
    for go in module.go_deps_files().map_err(hub)? {
        let manifest = path(go.go_mod)?;
        let lock = beside(&manifest, lock_of("go")?);
        sets.push(hub_set("go", Ecosystem::Go, vec![manifest], vec![lock])?);
    }
    for tag in module.ruby_locks().map_err(hub)? {
        let lock = path(tag.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            tag.name,
            Ecosystem::Ruby,
            vec![in_dir(&dir, manifest_of("ruby")?)],
            vec![lock, in_dir(&dir, gemfile_lock()?)],
        )?);
    }
    Ok(())
}

fn cpan_pub_hex_composer_sets(
    module: &dx_module_bazel::ModuleFile,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for cpan in module.cpan_installs().map_err(hub)? {
        let lock = path(cpan.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            cpan.name,
            Ecosystem::Cpan,
            vec![in_dir(&dir, manifest_of("cpan")?)],
            vec![in_dir(&dir, cpanfile_snapshot()?), lock],
        )?);
    }
    for pub_lock in module.pub_locks().map_err(hub)? {
        let dir = manifest_dir(slice::from_ref(&path(pub_lock.lock)?));
        sets.push(hub_set(
            pub_lock.name,
            Ecosystem::Pub,
            vec![in_dir(&dir, manifest_of("pub")?)],
            vec![in_dir(&dir, lock_of("pub")?)],
        )?);
    }
    for entry in module.mix_locks().map_err(hub)? {
        let dir = manifest_dir(slice::from_ref(&path(entry.lock)?));
        sets.push(hub_set(
            entry.name,
            Ecosystem::Hex,
            vec![in_dir(&dir, manifest_of("hex")?)],
            vec![in_dir(&dir, mix_lock()?)],
        )?);
    }
    for tag in module.composer_locks().map_err(hub)? {
        let lock = path(tag.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            tag.name,
            Ecosystem::Composer,
            vec![in_dir(&dir, manifest_of("composer")?)],
            vec![lock, in_dir(&dir, composer_lock()?)],
        )?);
    }
    Ok(())
}

fn fpm_dub_zig_luarocks_sets(
    module: &dx_module_bazel::ModuleFile,
    read: &dyn Fn(&str) -> Result<String, String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for fpm in module.fpm_locks().map_err(hub)? {
        let lock = path(fpm.lock)?;
        let manifest = in_dir(&manifest_dir(slice::from_ref(&lock)), manifest_of("fpm")?);
        sets.push(hub_set(
            fpm.name,
            Ecosystem::Fpm,
            vec![manifest],
            vec![lock],
        )?);
    }
    for dub in module.dub_locks().map_err(hub)? {
        let lock = path(dub.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let dub_manifest = manifest_of("dub")?;
        let manifest = dub_manifests()?
            .map(|file| in_dir(&dir, file))
            .find(|candidate| read(candidate).is_ok())
            .unwrap_or_else(|| in_dir(&dir, dub_manifest));
        sets.push(hub_set(
            dub.name,
            Ecosystem::Dub,
            vec![manifest],
            vec![lock, in_dir(&dir, dub_selections()?)],
        )?);
    }
    for zig in module.zig_locks().map_err(hub)? {
        let lock = path(zig.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            zig.name,
            Ecosystem::Zig,
            vec![in_dir(&dir, manifest_of("zig")?)],
            vec![lock],
        )?);
    }
    for luarocks in module.luarocks_locks().map_err(hub)? {
        let lock = path(luarocks.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            luarocks.name,
            Ecosystem::LuaRocks,
            vec![in_dir(&dir, "*.rockspec")],
            vec![lock],
        )?);
    }
    Ok(())
}

fn opam_cabal_ansible_bicep_sets(
    module: &dx_module_bazel::ModuleFile,
    read: &dyn Fn(&str) -> Result<String, String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for opam in module.opam_packages().map_err(hub)? {
        let lock = path(opam.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let (manifests, mut locks) = opam_lock_inputs(&dir, &read(&lock).unwrap_or_default());
        locks.push(lock);
        sets.push(hub_set(opam.name, Ecosystem::Opam, manifests, locks)?);
    }
    for haskell in module.haskell_packages().map_err(hub)? {
        let deps = path(haskell.lock)?;
        let dir = manifest_dir(slice::from_ref(&deps));
        let mut locks = vec![in_dir(&dir, cabal_freeze()?), deps];
        let stack = in_dir(&dir, STACK_LOCK);
        if read(&stack).is_ok() {
            locks.push(stack);
        }
        sets.push(hub_set(
            haskell.name,
            Ecosystem::Cabal,
            vec![in_dir(&dir, manifest_of("cabal")?)],
            locks,
        )?);
    }
    for ansible in module.ansible_collections().map_err(hub)? {
        let lock = path(ansible.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            ansible.name,
            Ecosystem::Ansible,
            vec![in_dir(&dir, manifest_of("ansible")?)],
            vec![lock],
        )?);
    }
    for bicep in module.bicep_locks().map_err(hub)? {
        let lock = path(bicep.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            bicep.name,
            Ecosystem::Bicep,
            vec![in_dir(&dir, manifest_of("bicep")?)],
            vec![lock],
        )?);
    }
    Ok(())
}

fn julia_swiftpm_nuget_sets(
    module: &dx_module_bazel::ModuleFile,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for julia in module.julia_manifests().map_err(hub)? {
        let dir = manifest_dir(slice::from_ref(&path(julia.lockfile)?));
        sets.push(hub_set(
            julia.name,
            Ecosystem::Julia,
            vec![in_dir(&dir, manifest_of("julia")?)],
            vec![
                in_dir(&dir, julia_manifest()?),
                in_dir(&dir, lock_of("julia")?),
            ],
        )?);
    }
    for swift in module.swiftpm_locks().map_err(hub)? {
        let lock = path(swift.lock)?;
        sets.push(hub_set(
            swift.name,
            Ecosystem::SwiftPm,
            vec![beside(&lock, manifest_of("swiftpm")?)],
            vec![beside(&lock, package_resolved()?), lock],
        )?);
    }
    for nuget in module.nuget_locks().map_err(hub)? {
        let lock = path(nuget.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            nuget.name,
            Ecosystem::Nuget,
            vec![in_dir(&dir, manifest_of("nuget")?)],
            vec![lock, in_dir(&dir, paket_lock()?)],
        )?);
    }
    Ok(())
}

fn beside(file: &str, name: &str) -> String {
    in_dir(&manifest_dir(&[file.to_owned()]), name)
}

fn hub_set(
    name: &str,
    ecosystem: Ecosystem,
    manifests: Vec<String>,
    locks: Vec<String>,
) -> Result<DependencySet, DependencySetsError> {
    let mut scopes = BTreeSet::new();
    for file in manifests.iter().chain(&locks) {
        if file != MODULE_BAZEL {
            let _inserted_6 = scopes.insert(manifest_dir(slice::from_ref(file)));
        }
    }
    let set = DependencySet {
        ecosystem,
        locks,
        manifests,
        name: name.to_owned(),
        repository: ecosystem.uses_repository().then(|| name.to_owned()),
        scopes: scopes.into_iter().collect(),
    };
    validate_set(&set)?;
    Ok(set)
}

fn validate_set(set: &DependencySet) -> Result<(), DependencySetsError> {
    let name = &set.name;
    if !valid_name(name) {
        return Err(DependencySetsError::InvalidName { name: name.clone() });
    }
    for path in set.manifests.iter().chain(&set.locks) {
        if path.is_empty() || escapes_workspace(path) {
            return Err(DependencySetsError::EscapingPath {
                name: name.clone(),
                path: path.clone(),
            });
        }
    }
    for manifest in &set.manifests {
        let file = manifest.rsplit('/').next().unwrap_or(manifest);
        let allowed = set.ecosystem.alt_manifests().iter().any(|alt| alt == file)
            || (set.ecosystem == Ecosystem::Opam
                && Path::new(file)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("opam"))
                && file != ".opam");
        if file != set.ecosystem.manifest_name() && !allowed {
            return Err(DependencySetsError::InvalidManifest {
                ecosystem: set.ecosystem.name(),
                name: name.clone(),
                path: manifest.clone(),
                want: set.ecosystem.manifest_name(),
            });
        }
    }
    if let Some(repository) = set.repository.as_ref()
        && !valid_repository(repository)
    {
        return Err(DependencySetsError::InvalidRepository {
            name: name.clone(),
            repository: repository.clone(),
        });
    }
    Ok(())
}

fn valid_repository(repository: &str) -> bool {
    let mut chars = repository.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '.' || char == '-')
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    for char in chars {
        if !(char.is_ascii_alphanumeric() || char == '_' || char == '.' || char == '-') {
            return false;
        }
    }
    true
}

fn escapes_workspace(path: &str) -> bool {
    if path.contains('\\') || path.starts_with('/') || has_drive_prefix(path) {
        return true;
    }
    if Path::new(path)
        .components()
        .any(|component| matches!(component, Component::Prefix(_) | Component::RootDir))
    {
        return true;
    }
    let mut depth = 0i32;
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                depth = depth.saturating_sub(1i32);
                if depth < 0i32 {
                    return true;
                }
            }
            _ => depth = depth.saturating_add(1i32),
        }
    }
    false
}

const fn has_drive_prefix(path: &str) -> bool {
    matches!(path.as_bytes(), &[first, b':', ..] if first.is_ascii_alphabetic())
}

/// Manifest dir.
#[must_use]
#[inline]
pub fn manifest_dir(manifests: &[String]) -> String {
    let first = manifests.first().map_or("", String::as_str);
    match first.rsplit_once('/') {
        Some((dir, _)) => dir.to_owned(),
        None => ".".to_owned(),
    }
}

fn check_conflicts(sets: &[DependencySet]) -> Result<(), DependencySetsError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for set in sets {
        if !seen.insert(set.name.as_str()) {
            return Err(DependencySetsError::DuplicateName {
                name: set.name.clone(),
            });
        }
    }
    let mut writers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for set in sets {
        let manifests: &[String] = if set.ecosystem.shared_manifest() {
            &[]
        } else {
            &set.manifests
        };
        for path in manifests.iter().chain(set.locks.iter()) {
            writers
                .entry(path.as_str())
                .or_default()
                .push(set.name.as_str());
        }
    }
    for (path, mut names) in writers {
        names.sort_unstable();
        names.dedup();
        if names.len() > 1 {
            return Err(DependencySetsError::ConflictingOwnership {
                names: names.join(", "),
                path: path.to_owned(),
            });
        }
    }
    Ok(())
}

fn npm_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && !part.starts_with('_')
        && part.chars().all(|char| {
            char.is_ascii_lowercase()
                || char.is_ascii_digit()
                || char == '.'
                || char == '_'
                || char == '-'
        })
}

fn validate_package(ecosystem: Ecosystem, package: &str) -> Result<(), &'static str> {
    match ecosystem {
        Ecosystem::Npm => {
            let valid = package.strip_prefix('@').map_or_else(
                || npm_part(package),
                |scoped| {
                    scoped
                        .split_once('/')
                        .is_some_and(|(scope, name)| npm_part(scope) && npm_part(name))
                },
            );
            if valid {
                Ok(())
            } else {
                Err(NPM_PACKAGE_CHARSET)
            }
        }
        Ecosystem::Cargo => {
            if package
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphanumeric())
                && package
                    .chars()
                    .all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '-')
            {
                Ok(())
            } else {
                Err(CARGO_PACKAGE_CHARSET)
            }
        }
        Ecosystem::Maven => {
            let part = |part: &str| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-')
            };
            match package.split_once(':') {
                Some((group, artifact)) if part(group) && part(artifact) => Ok(()),
                _ => Err(MAVEN_PACKAGE_CHARSET),
            }
        }
        Ecosystem::Go => identity::validate_go(package),
        Ecosystem::Cpan => {
            let word = |part: &str| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            };
            if package.split("::").all(word) {
                Ok(())
            } else {
                Err(CPAN_PACKAGE_CHARSET)
            }
        }
        Ecosystem::Uv
        | Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Nuget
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
        | Ecosystem::Bicep => charset_package(ecosystem, package),
    }
}

fn charset_package(ecosystem: Ecosystem, package: &str) -> Result<(), &'static str> {
    let charset = match ecosystem {
        Ecosystem::Nuget => NUGET_PACKAGE_CHARSET,
        Ecosystem::Bazel => BAZEL_PACKAGE_CHARSET,
        Ecosystem::Ruby => RUBY_PACKAGE_CHARSET,
        Ecosystem::PowerShell => POWERSHELL_PACKAGE_CHARSET,
        Ecosystem::LuaRocks => LUAROCKS_PACKAGE_CHARSET,
        Ecosystem::Uv
        | Ecosystem::Npm
        | Ecosystem::Cargo
        | Ecosystem::Maven
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => UV_PACKAGE_CHARSET,
    };
    if package.is_empty() {
        return Err(charset);
    }
    for char in package.chars() {
        if !(char.is_ascii_alphanumeric() || char == '_' || char == '.' || char == '-') {
            return Err(charset);
        }
    }
    Ok(())
}

/// Resolve.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn resolve(
    registry: &Registry,
    selectors: &[String],
) -> Result<Vec<ResolvedTarget>, DependencySetsError> {
    if selectors.is_empty() {
        return Ok(registry
            .sets
            .iter()
            .map(|set| ResolvedTarget {
                request: Selection::Full,
                set: ResolvedSet::of(set),
            })
            .collect());
    }
    let mut full: BTreeSet<&str> = BTreeSet::new();
    let mut packages: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for raw in selectors {
        match parse_selector(registry, raw)? {
            ParsedSelector::Set(name) => {
                let _inserted_5 = full.insert(name);
            }
            ParsedSelector::Package(name, package) => {
                packages.entry(name).or_default().push(package);
            }
            ParsedSelector::Scope(owners) => {
                for name in owners {
                    let _inserted_4 = full.insert(name);
                }
            }
        }
    }
    let mut resolved = Vec::new();
    for set in &registry.sets {
        let request = if full.contains(set.name.as_str()) {
            Some(Selection::Full)
        } else {
            packages.remove(set.name.as_str()).map(|mut names| {
                names.sort();
                names.dedup();
                Selection::Packages(names)
            })
        };
        if let Some(selection) = request {
            resolved.push(ResolvedTarget {
                request: selection,
                set: ResolvedSet::of(set),
            });
        }
    }
    Ok(resolved)
}

fn parse_selector<'src>(
    registry: &'src Registry,
    text: &str,
) -> Result<ParsedSelector<'src>, DependencySetsError> {
    let names = registry.name_list();
    if text.contains(':') {
        if let Some((head, tail)) = text.split_once(':')
            && let Some(set) = registry.find(head)
        {
            if tail.is_empty() {
                return Err(DependencySetsError::InvalidPackage {
                    package: tail.to_owned(),
                    reason: "package identity is empty",
                    set: set.name.clone(),
                });
            }
            if let Err(reason) = validate_package(set.ecosystem, tail) {
                return Err(DependencySetsError::InvalidPackage {
                    package: tail.to_owned(),
                    reason,
                    set: set.name.clone(),
                });
            }
            return Ok(ParsedSelector::Package(&set.name, tail.to_owned()));
        }
        if text.starts_with("//") || text.starts_with('@') {
            return scope_selector(registry, text, &names);
        }
        return Err(DependencySetsError::UnknownSelector {
            names,
            selector: text.to_owned(),
        });
    }
    if let Some(set) = registry.find(text) {
        return Ok(ParsedSelector::Set(&set.name));
    }
    if is_scope_shape(text) {
        return scope_selector(registry, text, &names);
    }
    Err(DependencySetsError::UnknownSelector {
        names,
        selector: text.to_owned(),
    })
}

fn is_scope_shape(text: &str) -> bool {
    text == "..."
        || text == "//..."
        || text.starts_with("//")
        || text.starts_with("./")
        || text.starts_with('/')
        || text.contains('/')
        || text.ends_with("/...")
}

fn scope_selector<'src>(
    registry: &'src Registry,
    text: &str,
    names: &str,
) -> Result<ParsedSelector<'src>, DependencySetsError> {
    let owners = owning_sets(registry, text);
    if owners.is_empty() {
        return Err(DependencySetsError::NoOwningSet {
            names: names.to_owned(),
            scope: text.to_owned(),
        });
    }
    Ok(ParsedSelector::Scope(owners))
}

fn normalize_scope(text: &str) -> (String, bool) {
    if text == "..." || text == "//..." {
        return (String::new(), true);
    }
    let (mut path, recursive) = text.strip_suffix("/...").map_or_else(
        || (text.to_owned(), false),
        |prefix| (prefix.to_owned(), true),
    );
    let label = path.starts_with("//") || path.starts_with('@');
    if let Some(rest) = path.strip_prefix("//") {
        path = rest.to_owned();
    }
    while let Some(rest) = path.strip_prefix("./") {
        path = rest.to_owned();
    }
    while path.ends_with('/') && path.len() > 1 {
        let _output_4 = path.pop();
    }
    if label && let Some((before, _)) = path.split_once(':') {
        path = before.to_owned();
    }
    (path, recursive)
}

fn scope_covers(scope: &str, package: &str) -> bool {
    match package.strip_prefix(scope) {
        Some("") => true,
        Some(rest) => rest.starts_with('/'),
        None => false,
    }
}

fn declared_file_path(target: &str) -> Option<String> {
    if target.ends_with("...") {
        return None;
    }
    if let Some(rest) = target.strip_prefix("//") {
        let (package, name) = rest.split_once(':')?;
        if name.is_empty() {
            return None;
        }
        return Some(if package.is_empty() {
            name.to_owned()
        } else {
            format!("{package}/{name}")
        });
    }
    let mut path = target;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    (!path.is_empty() && !path.contains(':')).then(|| path.to_owned())
}

/// Owning sets.
#[must_use]
#[inline]
pub fn owning_sets<'src>(registry: &'src Registry, target: &str) -> Vec<&'src str> {
    if target.starts_with('@') {
        return Vec::new();
    }
    if !target.contains("MODULE.bazel")
        && let Some(path) = declared_file_path(target)
    {
        let mut owners: Vec<&str> = registry
            .sets
            .iter()
            .filter(|set| {
                set.manifests
                    .iter()
                    .chain(&set.locks)
                    .any(|file| *file == path)
            })
            .map(|set| set.name.as_str())
            .collect();
        if !owners.is_empty() {
            owners.sort_unstable();
            return owners;
        }
    }
    let (mut package, recursive) = normalize_scope(target);
    if package == "." {
        package.clear();
    }
    if package.is_empty() {
        if recursive || target.contains("MODULE.bazel") {
            return registry.sets.iter().map(|set| set.name.as_str()).collect();
        }
        return registry
            .sets
            .iter()
            .filter(|set| set.scopes.iter().any(|scope| scope == "."))
            .map(|set| set.name.as_str())
            .collect();
    }
    let mut owners: BTreeSet<&str> = BTreeSet::new();
    for set in &registry.sets {
        for scope in &set.scopes {
            if scope_covers(scope, &package) {
                let _inserted_3 = owners.insert(set.name.as_str());
                break;
            }
        }
    }
    if recursive {
        for set in &registry.sets {
            for scope in &set.scopes {
                if scope_covers(&package, scope) {
                    let _inserted_2 = owners.insert(set.name.as_str());
                    break;
                }
            }
        }
    }
    let mut ordered: Vec<&str> = registry
        .sets
        .iter()
        .map(|set| set.name.as_str())
        .filter(|name| owners.contains(name))
        .collect();
    ordered.sort_unstable();
    ordered
}

/// Check files.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_files(
    workspace: &Path,
    set: &ResolvedSet,
    need_lock: bool,
) -> Result<(), DependencySetsError> {
    let missing = |path: &str| DependencySetsError::MissingFile {
        name: set.name.clone(),
        path: path.to_owned(),
        rel: MODULE_BAZEL.to_owned(),
    };
    let outside = |path: &str| DependencySetsError::OutsideWorkspace {
        name: set.name.clone(),
        path: path.to_owned(),
        rel: MODULE_BAZEL.to_owned(),
    };
    for path in &set.manifests {
        let _output_3 = resolve_existing(workspace, path, &missing, &outside)?;
    }
    for path in &set.locks {
        if need_lock {
            let _output_2 = resolve_existing(workspace, path, &missing, &outside)?;
        } else {
            match workspace::resolve_target_in_workspace(workspace, path) {
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) if error.kind() == ErrorKind::InvalidInput => {
                    return Err(outside(path));
                }
                Err(error) => {
                    return Err(DependencySetsError::Read {
                        detail: error.to_string(),
                        rel: path.clone(),
                    });
                }
            }
        }
    }
    Ok(())
}

fn resolve_existing(
    workspace: &Path,
    path: &str,
    missing: &dyn Fn(&str) -> DependencySetsError,
    outside: &dyn Fn(&str) -> DependencySetsError,
) -> Result<PathBuf, DependencySetsError> {
    match workspace::resolve_in_workspace(workspace, path) {
        Ok(resolved) if resolved.is_file() => Ok(resolved),
        Ok(_) => Err(missing(path)),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(missing(path)),
        Err(error) if error.kind() == ErrorKind::InvalidInput => Err(outside(path)),
        Err(error) => Err(DependencySetsError::Read {
            detail: error.to_string(),
            rel: path.to_owned(),
        }),
    }
}

fn uv_workspace_root(path: &Path) -> bool {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str::<toml::Table>(&text).ok())
        .and_then(|table| table.get("tool")?.get("uv")?.get("workspace").map(|_| ()))
        .is_some()
}

fn parent_dirs(dir: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut current = Some(dir);
    while let Some(here) = current {
        out.push(here);
        current = match here.rsplit_once('/') {
            Some((parent, _)) => Some(parent),
            None if here != "." => Some("."),
            None => None,
        };
    }
    out
}

fn opam_lock_inputs(dir: &str, lock_text: &str) -> (Vec<String>, Vec<String>) {
    let json: serde_json::Value = serde_json::from_str(lock_text).unwrap_or_default();
    let names: Vec<&str> = json
        .get("inputs")
        .and_then(serde_json::Value::as_object)
        .map(|inputs| inputs.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let pick = |suffix: &str| {
        names
            .iter()
            .filter(|name| name.ends_with(suffix))
            .map(|name| in_dir(dir, name))
            .collect()
    };
    (pick(".opam"), pick(".opam.locked"))
}

fn in_dir(dir: &str, file: &str) -> String {
    match dir {
        "." => file.to_owned(),
        _ => format!("{dir}/{file}"),
    }
}

/// Check backend settings.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_backend_settings(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    match set.ecosystem {
        Ecosystem::Uv => check_uv_settings(workspace, set),
        Ecosystem::Npm => check_npm_layout(workspace, set),
        Ecosystem::Cpan => check_cpan_layout(workspace, set),
        Ecosystem::Hex => match hex_backend(set)? {
            Some(_) => Ok(()),
            None => check_pinned_lock(set, mix_lock()?),
        },
        Ecosystem::Julia => check_julia_layout(workspace, set),
        Ecosystem::Composer => check_composer_layout(set),
        Ecosystem::Opam => check_opam_layout(set),
        Ecosystem::Ansible => check_ansible_layout(set),
        Ecosystem::Cabal => check_cabal_layout(workspace, set),
        Ecosystem::Cargo => {
            check_pinned_lock(set, cargo_lock()?)?;
            check_cargo_hub(workspace, set).map(|_| ())
        }
        Ecosystem::Maven if maven_resolver_set(workspace, set) => {
            check_pinned_lock(set, Ecosystem::Maven.lockfile())
        }
        Ecosystem::Maven => check_maven_hub(workspace, set).map(|_| ()),
        Ecosystem::Go => check_go_layout(workspace, set),
        other @ (Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Nuget
        | Ecosystem::Pub
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::SwiftPm
        | Ecosystem::Bicep) => match other.lockfiles().first() {
            Some(lock) if other.lock_required() => check_pinned_lock(set, lock),
            _ => Ok(()),
        },
    }
}

fn check_cabal_layout(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, cabal_freeze()?)?;
    let Some(sidecar) = set.locks.iter().find(|lock| {
        Path::new(lock)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    }) else {
        return Ok(());
    };
    let stale = |detail: String| DependencySetsError::StaleCabalLock {
        detail,
        lock: sidecar.clone(),
        name: set.name.clone(),
    };
    let freeze = in_dir(&set.dir, cabal_freeze()?);
    let read = |file: &str| {
        fs::read_to_string(workspace.join(file))
            .map_err(|error| stale(format!("cannot read {file}: {error}")))
    };
    let freeze_text = read(&freeze)?;
    let json: serde_json::Value = serde_json::from_str(&read(sidecar)?)
        .map_err(|error| stale(format!("cannot parse it: {error}")))?;
    let pinned: BTreeSet<String> = freeze_text
        .replace("constraints:", ",")
        .split([',', '\n'])
        .filter_map(|entry| {
            let (name, version) = entry.trim().strip_prefix("any.")?.split_once(" ==")?;
            Some(format!("{name} {}", version.trim()))
        })
        .collect();
    let packages = json
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for package in packages {
        let (Some(name), Some(version)) = (
            package.get("name").and_then(serde_json::Value::as_str),
            package.get("version").and_then(serde_json::Value::as_str),
        ) else {
            continue;
        };
        if !pinned.contains(&format!("{name} {version}")) {
            return Err(stale(format!(
                "it has {name} {version}, but {freeze} does not"
            )));
        }
    }
    Ok(())
}

fn cpan_json_lock(set: &ResolvedSet) -> Option<&String> {
    set.locks.iter().find(|lock| {
        Path::new(lock)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    })
}

/// Julia target label.
#[must_use]
#[inline]
pub fn julia_target_label(workspace: &Path, set: &ResolvedSet, rule: &str) -> Option<String> {
    target_label_in(workspace, &set.dir, rule)
}

/// Target label in.
#[must_use]
#[inline]
pub fn target_label_in(workspace: &Path, dir: &str, rule: &str) -> Option<String> {
    let package = if dir == "." { "" } else { dir };
    let text = ["BUILD.bazel", "BUILD"]
        .iter()
        .find_map(|name| fs::read_to_string(workspace.join(package).join(name)).ok())?;
    let build = dx_module_bazel::ModuleFile::parse_build(&text).ok()?;
    let name = build.calls_named(rule).find_map(|call| call.str("name"))?;
    Some(format!("//{package}:{name}"))
}

fn check_cpan_layout(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, cpanfile_snapshot()?)?;
    let Some(lock) = cpan_json_lock(set) else {
        return Ok(());
    };
    let stale = |detail: String| DependencySetsError::StaleCpanLock {
        detail,
        lock: lock.clone(),
        name: set.name.clone(),
    };
    let snapshot = in_dir(&set.dir, cpanfile_snapshot()?);
    let snapshot_text = fs::read_to_string(workspace.join(&snapshot))
        .map_err(|error| stale(format!("cannot read {snapshot}: {error}")))?;
    let lock_text = fs::read_to_string(workspace.join(lock))
        .map_err(|error| stale(format!("cannot read {lock}: {error}")))?;
    let json: serde_json::Value = serde_json::from_str(&lock_text)
        .map_err(|error| stale(format!("cannot parse it: {error}")))?;
    let in_lock: BTreeSet<&str> = json
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|package| {
            package
                .get("archives")?
                .get(0)?
                .get("strip_prefix")?
                .as_str()
        })
        .collect();
    let mut in_snapshot = BTreeSet::new();
    let mut distributions = false;
    for line in snapshot_text.lines() {
        let indent = line.len().saturating_sub(line.trim_start().len());
        match indent {
            0 => distributions = line.trim() == "DISTRIBUTIONS",
            2 if distributions => {
                let _inserted = in_snapshot.insert(line.trim());
            }
            _ => {}
        }
    }
    if let Some(missing) = in_snapshot.difference(&in_lock).next() {
        return Err(stale(format!(
            "{snapshot} has {missing}, which the lock lacks"
        )));
    }
    if let Some(extra) = in_lock.difference(&in_snapshot).next() {
        return Err(stale(format!("it has {extra}, which {snapshot} lacks")));
    }
    Ok(())
}

fn check_julia_layout(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, julia_manifest()?)?;
    check_pinned_lock(set, lock_of("julia")?)?;
    let manifest = in_dir(&set.dir, julia_manifest()?);
    let bazel = in_dir(&set.dir, lock_of("julia")?);
    let stale = |lock: &str, detail: String| DependencySetsError::StaleJuliaLock {
        detail,
        lock: lock.to_owned(),
        name: set.name.clone(),
    };
    let read = |file: &str| {
        fs::read_to_string(workspace.join(file))
            .map_err(|error| stale(file, format!("cannot read it: {error}")))
    };
    let table: toml::Table = toml::from_str(&read(&manifest)?)
        .map_err(|error| stale(&manifest, format!("cannot parse it: {error}")))?;
    let mut in_manifest = BTreeMap::new();
    if let Some(deps) = table.get("deps").and_then(toml::Value::as_table) {
        for (name, entries) in deps {
            let versions = entries.as_array().into_iter().flatten();
            for version in versions.filter_map(|entry| entry.get("version")?.as_str()) {
                let _output = in_manifest.insert(name.as_str(), version);
            }
        }
    }
    let json: serde_json::Value = serde_json::from_str(&read(&bazel)?)
        .map_err(|error| stale(&bazel, format!("cannot parse it: {error}")))?;
    let in_bazel: BTreeMap<&str, &str> = json
        .as_object()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(name, entry)| Some((name.as_str(), entry.get("version")?.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    for (name, version) in &in_manifest {
        match in_bazel.get(name) {
            Some(other) if other == version => {}
            Some(other) => {
                return Err(stale(
                    &bazel,
                    format!("it has {name} {other}, but {manifest} has {version}"),
                ));
            }
            None => {
                return Err(stale(
                    &bazel,
                    format!("{manifest} has {name}, which it lacks"),
                ));
            }
        }
    }
    if let Some(extra) = in_bazel
        .keys()
        .find(|name| !in_manifest.contains_key(*name))
    {
        return Err(stale(
            &bazel,
            format!("it has {extra}, which {manifest} lacks"),
        ));
    }
    Ok(())
}

fn check_composer_layout(set: &ResolvedSet) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, composer_lock()?)
}

/// Cargo fetch repository.
#[must_use]
#[inline]
pub fn cargo_fetch_repository(workspace: &Path, set: &ResolvedSet) -> Option<String> {
    check_cargo_hub(workspace, set).ok()
}

fn check_cargo_hub(workspace: &Path, set: &ResolvedSet) -> Result<String, DependencySetsError> {
    let repository = set.repository.clone().unwrap_or_default();
    let unsupported = |detail: String| DependencySetsError::UnsupportedCargoHub {
        detail,
        name: set.name.clone(),
        repository: repository.clone(),
    };
    let root = fs::read_to_string(workspace.join(MODULE_BAZEL))
        .map_err(|error| unsupported(format!("cannot read {MODULE_BAZEL}: {error}")))?;
    let read_include = |label: &str| -> Result<String, dx_error::DxError> {
        let rel = dx_module_bazel::include_rel("", label).map_err(dx_error::DxError::failure)?;
        fs::read_to_string(workspace.join(rel)).map_err(|error| {
            dx_error::DxError::failure(format!("cannot read included {label}: {error}"))
        })
    };
    let modules = dx_module_bazel::load_with_includes(&root, &read_include)
        .map_err(|error| unsupported(error.to_string()))?;
    let mut hubs = Vec::new();
    for (index, module) in modules.iter().enumerate() {
        let found = module
            .cargo_hubs()
            .map_err(|error| unsupported(error.to_string()))?;
        hubs.extend(
            found
                .into_iter()
                .filter(|hub| hub.name == repository)
                .map(|hub| (index, hub)),
        );
    }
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
    let label = hub.cargo_lockfile.ok_or_else(|| {
        unsupported("the crate.from_cargo tag needs a literal cargo_lockfile".to_owned())
    })?;
    let declared = dx_module_bazel::label_path(label).map_err(unsupported)?;
    if declared != in_dir(&set.dir, cargo_lock()?) {
        return Err(unsupported(format!(
            "cargo_lockfile {label} is not the set's {} (want {declared})",
            in_dir(&set.dir, cargo_lock()?)
        )));
    }
    if let Some(lockfile) = hub.lockfile {
        let lock = dx_module_bazel::label_path(lockfile).map_err(unsupported)?;
        if !set.locks.contains(&lock) {
            return Err(unsupported(format!(
                "lockfile {lockfile} is not listed in the set's locks (want {lock})"
            )));
        }
    }
    let hub_manifests = hub
        .manifests
        .iter()
        .map(|manifest| dx_module_bazel::label_path(&manifest.value).map_err(unsupported))
        .collect::<Result<BTreeSet<_>, _>>()?;
    for manifest in &set.manifests {
        if !hub_manifests.contains(manifest) {
            return Err(unsupported(format!(
                "{manifest} is not one of the manifests of crate.from_cargo({repository:?})"
            )));
        }
    }
    Ok(visible.to_owned())
}

/// Maven resolver set.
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

/// Flutter pub set.
#[must_use]
#[inline]
pub fn flutter_pub_set(workspace: &Path, ecosystem: Ecosystem, manifests: &[String]) -> bool {
    ecosystem == Ecosystem::Pub
        && manifests.first().is_some_and(|manifest| {
            fs::read_to_string(workspace.join(manifest))
                .is_ok_and(|text| text.lines().any(|line| line.trim() == "sdk: flutter"))
        })
}

fn check_maven_hub(workspace: &Path, set: &ResolvedSet) -> Result<MavenHub, DependencySetsError> {
    let repository = set.repository.clone().unwrap_or_default();
    let unsupported = |detail: String| DependencySetsError::UnsupportedMavenHub {
        detail,
        name: set.name.clone(),
        repository: repository.clone(),
    };
    let root = fs::read_to_string(workspace.join(MODULE_BAZEL))
        .map_err(|error| unsupported(format!("cannot read {MODULE_BAZEL}: {error}")))?;
    let read_include = |label: &str| -> Result<String, dx_error::DxError> {
        let rel = dx_module_bazel::include_rel("", label).map_err(dx_error::DxError::failure)?;
        fs::read_to_string(workspace.join(rel)).map_err(|error| {
            dx_error::DxError::failure(format!("cannot read included {label}: {error}"))
        })
    };
    let modules = dx_module_bazel::load_with_includes(&root, &read_include)
        .map_err(|error| unsupported(error.to_string()))?;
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
                matches!(value, &dx_module_bazel::Value::Str(ref literal) if literal.value == repository)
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

/// Check lock ready.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_lock_ready(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    match set.ecosystem {
        Ecosystem::Maven if maven_resolver_set(workspace, set) => Ok(()),
        Ecosystem::Maven => {
            let hub = check_maven_hub(workspace, set)?;
            let unsupported = |detail: String| DependencySetsError::UnsupportedMavenHub {
                detail,
                name: set.name.clone(),
                repository: set.repository.clone().unwrap_or_default(),
            };
            match hub.policy {
                dx_module_bazel::RepinPolicy::Unset | dx_module_bazel::RepinPolicy::True => {}
                dx_module_bazel::RepinPolicy::False | dx_module_bazel::RepinPolicy::Computed => {
                    return Err(unsupported(
                        "fail_if_repin_required must stay true so a stale lock fails the check"
                            .to_owned(),
                    ));
                }
            }
            let text = fs::read_to_string(workspace.join(&hub.lock))
                .map_err(|error| unsupported(format!("cannot read {}: {error}", hub.lock)))?;
            let signed = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|json| {
                    let object = json.as_object()?.clone();
                    Some(MAVEN_SIGNATURES.iter().all(|key| object.contains_key(*key)))
                })
                .unwrap_or(false);
            if !signed {
                return Err(unsupported(format!(
                    "{} has no {} signatures; run dx update --apply first",
                    hub.lock,
                    MAVEN_SIGNATURES.join(" and ")
                )));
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

fn check_go_layout(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    let unsupported = |detail: String| DependencySetsError::UnsupportedGoLayout {
        detail,
        name: set.name.clone(),
    };
    check_pinned_lock(set, lock_of("go")?)?;
    let sum = in_dir(&set.dir, lock_of("go")?);
    if !matches!(set.locks.as_slice(), &[ref lock] if *lock == sum) {
        return Err(unsupported(format!(
            "locks must list exactly {sum} (the run writes the lock only)"
        )));
    }
    let Some(manifest) = set.manifests.first().filter(|_| set.manifests.len() == 1) else {
        return Err(unsupported(
            "a go set needs exactly one go manifest".to_owned(),
        ));
    };
    let text = fs::read_to_string(workspace.join(manifest))
        .map_err(|error| unsupported(format!("cannot read {manifest}: {error}")))?;
    let parsed = dx_gomod::parse_mod(&text)
        .map_err(|error| unsupported(format!("cannot parse {manifest}: {error}")))?;
    for replacement in &parsed.replace {
        if let &dx_gomod::GoReplacementTarget::FilePath(ref path) = &replacement.target {
            return Err(unsupported(format!(
                "{manifest} replaces {} with local path {path}; staging copies only the manifest and the lock",
                replacement.module
            )));
        }
    }
    let root = fs::read_to_string(workspace.join(MODULE_BAZEL))
        .map_err(|error| unsupported(format!("cannot read {MODULE_BAZEL}: {error}")))?;
    if root.lines().any(|line| {
        let code = line.split('#').next().unwrap_or("");
        code.contains("go_env")
    }) {
        return Err(unsupported(
            "go sets use the default public proxy and checksum database and do not read go_deps.config(go_env=...); private modules are not supported"
                .to_owned(),
        ));
    }
    Ok(())
}

fn check_pinned_lock(set: &ResolvedSet, file: &str) -> Result<(), DependencySetsError> {
    let lock = in_dir(&set.dir, file);
    if set.locks.contains(&lock) {
        return Ok(());
    }
    Err(DependencySetsError::MissingPinnedLock {
        ecosystem: set.ecosystem.name(),
        name: set.name.clone(),
        path: lock,
    })
}

fn check_ansible_layout(set: &ResolvedSet) -> Result<(), DependencySetsError> {
    if matches!(set.locks.as_slice(), &[ref lock] if Path::new(lock)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json")))
    {
        return Ok(());
    }
    Err(DependencySetsError::MissingPinnedLock {
        ecosystem: set.ecosystem.name(),
        name: set.name.clone(),
        path: "lock.json".to_owned(),
    })
}

fn check_opam_layout(set: &ResolvedSet) -> Result<(), DependencySetsError> {
    for manifest in &set.manifests {
        let lock = format!("{manifest}.locked");
        if !set.locks.contains(&lock) {
            return Err(DependencySetsError::MissingPinnedLock {
                ecosystem: set.ecosystem.name(),
                name: set.name.clone(),
                path: lock,
            });
        }
    }
    Ok(())
}

/// Npm backend.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn npm_backend(set: &ResolvedSet) -> Result<Option<NpmBackend>, AdoptError> {
    Ok([
        (lock_of("npm")?, NpmBackend::Pnpm),
        (YARN_LOCK, NpmBackend::Yarn),
        (NPM_LOCK, NpmBackend::Npm),
    ]
    .into_iter()
    .find(|entry| set.locks.contains(&in_dir(&set.dir, entry.0)))
    .map(|(_, backend)| backend))
}

/// Hex backend.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn hex_backend(set: &ResolvedSet) -> Result<Option<HexBackend>, AdoptError> {
    Ok([
        (mix_lock()?, HexBackend::Mix),
        (REBAR_LOCK, HexBackend::Rebar3),
    ]
    .into_iter()
    .find(|entry| set.locks.contains(&in_dir(&set.dir, entry.0)))
    .map(|(_, backend)| backend))
}

fn check_npm_layout(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    let lock = in_dir(&set.dir, lock_of("npm")?);
    let unsupported = |detail: String| DependencySetsError::UnsupportedNpmLayout {
        detail,
        dir: set.dir.clone(),
        name: set.name.clone(),
    };
    let backend = npm_backend(set)?.ok_or_else(|| {
        unsupported(format!(
            "locks must include {lock}, {}, or {}",
            in_dir(&set.dir, YARN_LOCK),
            in_dir(&set.dir, NPM_LOCK)
        ))
    })?;
    if backend != NpmBackend::Pnpm {
        return Ok(());
    }
    match nearest_parent_pnpm_workspace(workspace, set) {
        None | Some((_, true)) => Ok(()),
        Some((config, false)) => Err(unsupported(format!(
            "{config} makes pnpm write the parent workspace lock"
        ))),
    }
}

fn nearest_parent_pnpm_workspace(workspace: &Path, set: &ResolvedSet) -> Option<(String, bool)> {
    if workspace.join(in_dir(&set.dir, PNPM_WORKSPACE)).is_file() {
        return None;
    }
    for dir in parent_dirs(&set.dir).into_iter().skip(1) {
        let config = in_dir(dir, PNPM_WORKSPACE);
        if let Ok(text) = fs::read_to_string(workspace.join(&config)) {
            let root_only = pnpm_workspace_packages(&text) == [".".to_owned()];
            return Some((config, root_only));
        }
    }
    None
}

/// Npm ignore workspace.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn npm_ignore_workspace(workspace: &Path, set: &ResolvedSet) -> Result<bool, AdoptError> {
    Ok(set.ecosystem == Ecosystem::Npm
        && npm_backend(set)? == Some(NpmBackend::Pnpm)
        && nearest_parent_pnpm_workspace(workspace, set).is_some_and(|(_, root_only)| root_only))
}

fn pnpm_workspace_packages(text: &str) -> Vec<String> {
    let clean = |item: &str| {
        item.split(" #")
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(|ch| ch == '"' || ch == '\'')
            .to_owned()
    };
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("packages:") else {
            continue;
        };
        let rest_text = rest.split(" #").next().unwrap_or("").trim();
        if let Some(inline) = rest_text.strip_prefix('[') {
            let items = inline.trim_end_matches(']');
            out.extend(items.split(',').map(clean).filter(|item| !item.is_empty()));
            break;
        }
        for item in lines.by_ref() {
            let trimmed = item.trim();
            match trimmed.strip_prefix("- ") {
                Some(entry) => out.push(clean(entry)),
                None if !trimmed.is_empty() && !trimmed.starts_with('#') => break,
                None => {}
            }
        }
        break;
    }
    out
}

fn check_uv_settings(workspace: &Path, set: &ResolvedSet) -> Result<(), DependencySetsError> {
    let mut dir = Some(set.dir.as_str());
    while let Some(current) = dir {
        let prefix = match current {
            "." => String::new(),
            _ => format!("{current}/"),
        };
        let config = format!("{prefix}uv.toml");
        if workspace.join(&config).is_file() {
            return Err(DependencySetsError::UnsupportedSettings {
                detail: format!("{config} exists"),
                name: set.name.clone(),
            });
        }
        if current != set.dir {
            let parent = format!("{prefix}{}", manifest_of("uv")?);
            if uv_workspace_root(&workspace.join(&parent)) {
                return Err(DependencySetsError::UnsupportedSettings {
                    detail: format!("{parent} sets [tool.uv.workspace]"),
                    name: set.name.clone(),
                });
            }
        }
        dir = match current.rsplit_once('/') {
            Some((parent, _)) => Some(parent),
            None if current != "." => Some("."),
            None => None,
        };
    }
    for manifest in &set.manifests {
        let resolved = workspace::resolve_in_workspace(workspace, manifest).map_err(|error| {
            if error.kind() == ErrorKind::InvalidInput {
                DependencySetsError::OutsideWorkspace {
                    name: set.name.clone(),
                    path: manifest.clone(),
                    rel: MODULE_BAZEL.to_owned(),
                }
            } else {
                DependencySetsError::Read {
                    detail: error.to_string(),
                    rel: manifest.clone(),
                }
            }
        })?;
        let bytes = fs::read(resolved).map_err(|error| DependencySetsError::Read {
            detail: error.to_string(),
            rel: manifest.clone(),
        })?;
        let text = String::from_utf8(bytes).map_err(|error| DependencySetsError::NotUtf8 {
            detail: error.to_string(),
            rel: manifest.clone(),
        })?;
        let table: toml::Table =
            toml::from_str(&text).map_err(|error| DependencySetsError::InvalidToml {
                detail: error.to_string(),
                rel: manifest.clone(),
            })?;
        let unsupported: Vec<&str> = table
            .get("tool")
            .and_then(|tool| tool.get("uv"))
            .and_then(toml::Value::as_table)
            .map(|uv| {
                uv.keys()
                    .map(String::as_str)
                    .filter(|key| !UV_PROJECT_KEYS.contains(key))
                    .collect()
            })
            .unwrap_or_default();
        if !unsupported.is_empty() {
            return Err(DependencySetsError::UnsupportedSettings {
                detail: format!("{manifest} sets [tool.uv] {}", unsupported.join(", ")),
                name: set.name.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "dependency_sets_tests.rs"]
mod tests;
