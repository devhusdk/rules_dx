extern crate alloc;

pub mod ecosystem;

mod consistency;
mod entry;
mod labels;
mod toml_util;
mod types;
mod unused;
mod version;

pub use consistency::{cmd_consistency, cmd_locks, own_deps};
pub use ecosystem::ansible::{parse_ansible_lock, parse_ansible_manifest};
pub use ecosystem::cc::{parse_cc_lock, parse_cc_lock_sha};
pub use ecosystem::common::{normalize_lower, normalize_snake};
pub use ecosystem::dart::{parse_dart_lock, parse_dart_manifest_packages};
pub use ecosystem::dlang::parse_d_lock;
pub use ecosystem::dotnet::parse_nuget_lock;
pub use ecosystem::fortran::parse_fortran_lock;
pub use ecosystem::go::{go_module, parse_go_lock};
pub use ecosystem::haskell::parse_haskell_lock;
pub use ecosystem::js::parse_pnpm_lock;
pub use ecosystem::julia::parse_julia_lock;
pub use ecosystem::jvm::{parse_jvm_lock, parse_maven_artifacts_list};
pub use ecosystem::lua::parse_lua_lock;
pub use ecosystem::ocaml::parse_ocaml_lock;
pub use ecosystem::perl::parse_perl_lock;
pub use ecosystem::php::parse_php_lock;
pub use ecosystem::powershell::parse_powershell_lock;
pub use ecosystem::python::{normalize_py, parse_python_lock, satisfies_py};
pub use ecosystem::ruby::parse_ruby_lock;
pub use ecosystem::rust::{WorkspaceCrate, parse_rust_lock, workspace_crates};
pub use ecosystem::swift::parse_swift_lock;
pub use ecosystem::zig::parse_zig_lock;
pub use entry::{Removal, entry_lines, remove_entry};
pub use labels::{HubLabels, manifest_language};
pub use types::{
    DepInfo, DepcheckError, LockVersions, WorkspaceLocks, depcheck_failed, language_named,
};
pub use unused::{
    DeclaredDep, Origin, declared, declares_any, declares_roles, declares_unmanaged,
    may_run_commands,
};
pub use version::satisfies_for;

#[cfg(test)]
pub(crate) use version::{satisfies_non_semver, versions_equal};

#[cfg(test)]
mod tests;
