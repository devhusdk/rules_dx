extern crate alloc;

pub mod build_output;
pub mod build_scripts;
pub mod cargo_members;
pub mod cargo_paths;
mod configs;
pub mod dependency_sets;
pub mod error;
mod exclude;
pub mod families;
pub mod git_changes;
mod go_work;
pub mod includes;
pub mod init_dir;
pub mod licenses;
pub mod load_graph;
pub mod loaded_deps;
pub mod lock_hubs;
pub mod module_deps;
pub mod module_lock;
pub mod module_pin;
pub mod ownership;
mod placeable;
mod pnpm_locks;
pub mod preflight;
pub mod preset;
pub mod preset_fragment;
mod rule_keys;
pub mod scaffold;
mod source_tree;
pub mod status;
pub mod upgrade;
pub mod user_patches;
mod uv_locks;
pub mod version;
pub mod watch;

pub use build_scripts::build_scripts;
pub use cargo_members::{CargoMembers, cargo_lock_is_stale, plan_cargo_members};
pub use configs::{detected, old_formats, selected_tools};
pub use error::AdoptError;
pub use exclude::{excluded_scopes, packages_in};
pub use families::{FileSnapshot, SnapshotHandle, detected_families, families_of};
pub use git_changes::{
    ChangeKind, GitChange, dedupe_changes, dx_config_git_ignored, is_dx_state,
    nearest_package_pattern, parse_name_status_nul,
};
pub use init_dir::{
    DEFAULT_INIT_MODULE, fresh_blocker, fresh_module_file, init_dir_module, is_fresh_dir,
    validate_init_dir,
};
pub use licenses::{
    NeededLicense, accepted_license_ids, host_platform, known_license_ids, needed_licenses,
    render_license_accept,
};
pub use load_graph::{bazelrc_flag_labels, bazelrc_flag_targets, script_labels};
pub use loaded_deps::plan_loaded_deps;
pub use lock_hubs::{
    LockHubs, PNPM_SETTINGS, PnpmSettings, ResolverSet, Unlocked, UnlockedManifest, lock_inputs,
    plan_lock_hubs, plan_lock_hubs_for_init, plan_maven_repositories, plan_pnpm_settings,
    plan_pnpm_tool, resolver_sets, unlocked_manifests, wires_npm_folder,
};
pub use module_deps::{is_rules_dx_root, module_deps};
pub use module_pin::{
    ModuleEdit, plan_rules_dx_version, write_edit_or_create, write_edits_or_create,
    write_module_edit,
};
pub use ownership::Ownership;
pub use placeable::{
    Placeable, holder_packages, placeable_files, root_loads_rules_dx, sources_by_name,
};
pub use pnpm_locks::{
    PnpmProjects, StalePnpmLock, pnpm_importers, pnpm_lock_unusable, read_pnpm_lock,
    stale_pnpm_locks,
};
pub use preflight::{Finding, Preflight, preflight, render_plan_text};
pub use preset::{
    PresetDrift, PresetState, inspect_preset, preflight_preset, preset_drift, preset_files,
    preset_paths, write_preset,
};
pub use scaffold::{
    Applied, CONSUMER_WORKFLOW_PIN, CiProvider, FileKind, GITHUB_SETTINGS_STEPS, guessed_branch,
    owned_file_drift, plan_init_files, plan_init_files_at, preflight_destinations,
    refresh_scaffold, render_consumer_caller,
};
pub use source_tree::SourceTree;
pub use status::platform_key;
pub use status::{StatusCheck, observed_status_checks, render_status_text};
pub use upgrade::{
    UpgradeIntent, base_changes, merge_override, override_conflict_message,
    override_missing_base_message, upgrade_retry,
};
pub use user_patches::{UserPatches, plan_user_patches};
pub use uv_locks::{StaleUvLock, stale_uv_locks};
pub use version::{
    DX_VERSION, MODULE_VERSION, module_dependency_status, module_rules_dx_version, pin_is_valid,
    pin_rewrite_hint, read_module_dependency, read_version_pin, render_module_dependency,
    version_move_hint, version_pin_matches_module,
};
pub use watch::{WATCHABLE_COMMANDS, plan_watch};
