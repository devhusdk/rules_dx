//! Adopt planning for `rules_dx`.

#![deny(
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::string_slice
)]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

extern crate alloc;

/// Avro C++ plan.
pub mod avro_cpp;
/// Build output parsing.
pub mod build_output;
/// Default values.
pub mod defaults;
/// Dependency set planning.
pub mod dependency_sets;
/// Adopt errors.
pub mod error;
/// Language family detection.
pub mod families;
/// Git change parsing.
pub mod git_changes;
/// Fresh directory init.
pub mod init_dir;
/// Launcher files.
pub mod launcher;
/// License acceptance.
pub mod licenses;
/// Load graph queries.
pub mod load_graph;
/// Loaded dependency planning.
pub mod loaded_deps;
/// Lock hub planning.
pub mod lock_hubs;
/// Module dependency parsing.
pub mod module_deps;
/// Module lock files.
pub mod module_lock;
/// Module pin edits.
pub mod module_pin;
/// File ownership.
pub mod ownership;
/// Preflight checks.
pub mod preflight;
/// Preset files.
pub mod preset;
/// Preset fragments.
pub mod preset_fragment;
/// Rule keys.
mod rule_keys;
/// Scaffold files.
pub mod scaffold;
/// Status checks.
pub mod status;
/// Upgrade planning.
pub mod upgrade;
/// User patches.
pub mod user_patches;
/// Version pins.
pub mod version;
/// Watch mode.
pub mod watch;

pub use avro_cpp::{AvroCpp, plan_avro_cpp};
pub use error::AdoptError;
pub use families::{
    FileSnapshot, consumer_file_extensions, consumer_quality_marks, detected_families,
    file_extensions, project_quality_marks, quality_marks,
};
pub use git_changes::{
    ChangeKind, DEFAULT_BRANCH_CANDIDATES, GitChange, dedupe_changes, dx_config_git_ignored,
    is_dx_state, nearest_package_pattern, parse_name_status_nul,
};
pub use init_dir::{
    DEFAULT_INIT_MODULE, FRESH_BAZEL_VERSION, fresh_blocker, init_dir_module, is_fresh_dir,
    plan_fresh_files, validate_init_dir,
};
pub use launcher::{
    BAZEL_WRAPPER_BAT_REL, BAZEL_WRAPPER_SH_REL, LAUNCHER_CMD_REL, LAUNCHER_SH_REL, LauncherPins,
    LauncherState, RELEASE_ASSETS, init_apply_command, launcher_state, plan_launcher_files,
    refresh_launcher_files, release_pins, render_bazel_wrapper_bat, render_bazel_wrapper_sh,
    render_launcher_cmd, render_launcher_sh, stale_launchers, write_launcher_files,
};
pub use licenses::{
    NeededLicense, accepted_license_ids, host_platform, known_license_ids, needed_licenses,
    render_license_accept,
};
pub use load_graph::{
    BzlImpact, ImplicitDependencies, bazelrc_flag_targets, bzl_impact, external_repos,
    implicit_dependencies, module_inputs, repo_impact,
};
pub use loaded_deps::plan_loaded_deps;
pub use lock_hubs::{
    LockHubs, PNPM_SETTINGS, RESOLVER_LOCKS, ResolverSet, plan_lock_hubs, plan_pnpm_settings,
    plan_pnpm_tool, resolver_sets, unlocked_manifests,
};
pub use module_deps::{is_rules_dx_root, module_deps};
pub use module_pin::{ModuleEdit, plan_rules_dx_version, write_edit_or_create, write_module_edit};
pub use ownership::Ownership;
pub use preflight::{Finding, Preflight, preflight, render_plan_text, workspace_finding};
pub use preset::{
    PresetDrift, PresetState, inspect_preset, preflight_preset, preset_drift, preset_files,
    preset_paths, write_preset,
};
pub use scaffold::{
    Applied, CONSUMER_WORKFLOW_PIN, CiProvider, FileKind, GITHUB_SETTINGS_NOTES,
    bazelignore_covers_dx, owned_file_drift, plan_init_files, plan_init_files_at,
    preflight_destinations, refresh_scaffold, render_consumer_caller, render_consumer_module_setup,
    render_gitlab_caller,
};
pub use status::{StatusCheck, observed_status_checks, render_status_text};
pub use upgrade::{
    UpgradeIntent, base_changes, merge_override, override_conflict_message,
    override_missing_base_message, upgrade_recovery_message, upgrade_retry_command,
};
pub use user_patches::{UserPatches, plan_user_patches};
pub use version::{
    DX_VERSION, MODULE_VERSION, local_path_overrides, module_dependency_status,
    module_rules_dx_version, pin_is_valid, pin_rewrite_hint, read_module_dependency,
    read_version_pin, read_version_pins, refresh_stale_pins, refresh_stale_pins_from_env,
    render_module_dependency, version_pin_matches_module, write_version_pin, write_version_pins,
};
pub use watch::{WATCHABLE_COMMANDS, plan_watch};
