mod backends;
mod discovery;
mod file_checks;
mod go_settings;
mod hub_repositories;
mod hubs;
mod layouts;
mod lock_files;
mod members;
mod npm;
mod selectors;
mod types;
mod uv;
mod validation;

#[cfg(test)]
mod tests;
pub use self::backends::{HexBackend, hex_backend};
pub(crate) use self::discovery::{GLOB_META, cargo_workspace_manifests, hub_locks_without_sets};
pub use self::discovery::{
    UnlockedHub, discover, discover_with_dirs, is_go_config_repository, is_lock_repository, load,
    lock_extension_imports, named_files, unbuilt_lock_packages, unlocked_hubs,
};
pub use self::file_checks::{check_backend_settings, check_files};
pub use self::go_settings::go_settings;
pub use self::hub_repositories::HubRepositories;
pub(crate) use self::hubs::has_inputs;
pub use self::hubs::{
    cargo_fetch_repository, check_lock_ready, flutter_pub_set, maven_resolver_set, resolver_applies,
};
pub use self::layouts::missing_opam_lock;
pub use self::lock_files::{
    cabal_freeze, cargo_lock, composer_lock, cpanfile_snapshot, dub_selections, gemfile_lock,
    json_locks, julia_manifest, luarocks_lock, mix_lock, package_resolved, paket_lock,
};
pub use self::members::{cabal_packages, locked_members};
pub(crate) use self::npm::shares_pnpm_lock;
pub use self::npm::{PnpmLayout, npm_ignore_workspace, pnpm_layout};
pub use self::selectors::{Selectors, select, split_selectors};
pub use self::types::{
    DependencySet, DependencySetsError, Registry, RepoHub, ResolvedSet, ResolvedTarget, Selection,
    UnreadCargo,
};
pub(crate) use self::uv::below_uv_workspace;
pub use self::uv::uv_package_flags;
pub use dx_ecosystems::{Ecosystem, SUPPORTED_ECOSYSTEMS};

pub const MODULE_BAZEL: &str = "MODULE.bazel";

pub const REBAR_CONFIG: &str = "rebar.config";

pub const REBAR_LOCK: &str = "rebar.lock";

pub const STACK_LOCK: &str = dx_lockfiles::stack::LOCK;

pub const PNPM_WORKSPACE: &str = "pnpm-workspace.yaml";
