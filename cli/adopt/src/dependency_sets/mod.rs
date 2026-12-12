mod backends;
mod discovery;
mod file_checks;
mod hubs;
mod layouts;
mod lock_files;
mod npm;
mod selectors;
mod types;
mod uv;
mod validation;

#[cfg(test)]
#[path = "../dependency_sets_tests.rs"]
mod tests;
pub use self::backends::{HexBackend, NpmBackend, hex_backend, npm_backend};
pub use self::discovery::{discover, discover_with_dirs, load, unbuilt_cargo_packages};
pub use self::file_checks::{check_backend_settings, check_files};
pub use self::hubs::{
    cargo_fetch_repository, check_lock_ready, flutter_pub_set, maven_resolver_set,
};
#[cfg(test)]
use self::layouts::{
    check_ansible_layout, check_cabal_layout, check_julia_layout, check_opam_layout,
};
pub use self::layouts::{julia_target_label, target_label_in};
pub use self::lock_files::{
    cabal_freeze, cargo_lock, composer_lock, cpanfile_snapshot, dub_selections, gemfile_lock,
    julia_manifest, luarocks_lock, mix_lock, package_resolved, paket_lock,
};
pub use self::npm::npm_ignore_workspace;
pub use self::selectors::{owning_sets, resolve};
pub use self::types::{
    DependencySet, DependencySetsError, Registry, ResolvedSet, ResolvedTarget, Selection,
};
pub use self::validation::manifest_dir;
#[cfg(test)]
use self::validation::{
    CARGO_PACKAGE_CHARSET, MAVEN_PACKAGE_CHARSET, NUGET_PACKAGE_CHARSET,
    POWERSHELL_PACKAGE_CHARSET, RUBY_PACKAGE_CHARSET, check_conflicts, hub_set, validate_package,
};
#[cfg(test)]
use alloc::collections::{BTreeMap, BTreeSet};
pub use dx_ecosystems::{Ecosystem, SUPPORTED_ECOSYSTEMS};
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::path::Path;

pub const MODULE_BAZEL: &str = "MODULE.bazel";

pub const REBAR_CONFIG: &str = "rebar.config";

pub const REBAR_LOCK: &str = "rebar.lock";

pub const STACK_LOCK: &str = "stack.yaml.lock";

pub const YARN_LOCK: &str = "yarn.lock";

pub const NPM_LOCK: &str = "package-lock.json";

pub const PNPM_WORKSPACE: &str = "pnpm-workspace.yaml";
