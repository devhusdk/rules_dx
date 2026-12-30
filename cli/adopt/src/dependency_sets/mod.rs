mod discovery;
mod file_checks;
mod go_settings;
mod hub_repositories;
mod hubs;
mod layouts;
mod lock_files;
mod members;
mod npm;
pub(crate) mod python_version;
mod selectors;
mod types;
mod uv;
mod validation;

#[cfg(test)]
mod tests;
pub(crate) use self::discovery::{GLOB_META, cargo_workspace_manifests};
pub use self::discovery::{
    GO_CONFIG_REPOSITORY, UnlockedHub, discover, discover_with_dirs, is_go_config_repository,
    is_lock_repository, load, lock_extension_imports, named_files, unbuilt_lock_packages,
    unlocked_hubs,
};
pub use self::file_checks::{check_backend_settings, check_files};
pub use self::go_settings::{go_module_settings, go_settings};
pub use self::hub_repositories::{HubRepositories, go_repository_names};
pub use self::hubs::{
    cargo_fetch_repository, check_lock_ready, flutter_pub_set, flutter_pubspec, maven_resolver_set,
    resolver_applies,
};
pub use self::layouts::missing_opam_lock;
pub use self::lock_files::{
    cabal_freeze, cargo_lock, composer_lock, cpanfile_snapshot, dub_selections, gemfile_lock,
    json_locks, julia_manifest, luarocks_lock, mix_lock, package_resolved,
};
pub use self::members::{cabal_manifests, cabal_packages, locked_members};
pub(crate) use self::npm::shares_pnpm_lock;
pub use self::npm::{PnpmLayout, npm_ignore_workspace, pnpm_layout};
pub use self::selectors::{Selectors, select, selects_file, selects_workspace, split_selectors};
pub use self::types::{
    DependencySet, DependencySetsError, Registry, RepoHub, ResolvedSet, ResolvedTarget, Selection,
    UnreadCargo,
};
pub(crate) use self::uv::below_uv_workspace;
pub(crate) use self::uv::requires_python;
pub use self::uv::{
    PythonLeftOut, locked_without_python, python_advice, python_left_out, uv_package_flags,
};
pub use dx_ecosystems::{Ecosystem, SUPPORTED_ECOSYSTEMS};

pub const MODULE_BAZEL: &str = "MODULE.bazel";

pub const PNPM_WORKSPACE: &str = "pnpm-workspace.yaml";
