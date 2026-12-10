#![cfg_attr(
    all(test, unix),
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

extern crate alloc;

pub mod avro_cpp;
pub mod build_output;
pub mod defaults;
pub mod dependency_sets;
pub mod error;
pub mod families;
pub mod git_changes;
pub mod init_dir;
pub mod licenses;
pub mod load_graph;
pub mod loaded_deps;
pub mod lock_hubs;
pub mod module_deps;
pub mod module_lock;
pub mod module_pin;
pub mod ownership;
pub mod preflight;
pub mod preset;
pub mod preset_fragment;
mod rule_keys;
pub mod scaffold;
pub mod status;
pub mod upgrade;
pub mod user_patches;
pub mod version;
pub mod watch;

pub use avro_cpp::{AvroCpp, plan_avro_cpp};
pub use error::AdoptError;
pub use families::{
    FileSnapshot, consumer_file_extensions, consumer_quality_marks, content_marks,
    detected_families, file_extensions, project_quality_marks, quality_marks,
};
pub use git_changes::{
    ChangeKind, DEFAULT_BRANCH_CANDIDATES, GitChange, dedupe_changes, dx_config_git_ignored,
    is_dx_state, nearest_package_pattern, parse_name_status_nul,
};
pub use init_dir::{
    DEFAULT_INIT_MODULE, FRESH_BAZEL_VERSION, fresh_blocker, init_dir_module, is_fresh_dir,
    plan_fresh_files, validate_init_dir,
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
pub use module_pin::{
    ModuleEdit, plan_rules_dx_version, write_edit_or_create, write_edits_or_create,
    write_module_edit,
};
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
    read_version_pin, render_module_dependency, version_pin_matches_module,
};
pub use watch::{WATCHABLE_COMMANDS, plan_watch};
