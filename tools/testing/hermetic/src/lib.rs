// LCOV_EXCL_STOP - reason: end isolated qualification, issue: 1758

mod constants;
mod evidence;
mod isolation;
mod manifest;
mod paths;
mod probes;
mod qualify;
mod session;
mod startup;
mod workspace;

#[cfg(test)]
mod tests;

pub use crate::constants::{
    AMBIENT_MARKER, AMBIENT_TOOLS, APPCONTAINER_ENV, COMMAND_LINE_LIMIT, DX_PROBES, HOME_CONFIG,
    HOME_MARKER, HOME_RC, IP_CANDIDATES, LEAKS_PACKAGE, MACOS_DENIED_MARKER, MISS_MARKER,
    NETWORK_MARKER, REQUIRED_PROBES, SCHEMA, SDK_DIR_PREFIXES, SDK_DIRS, TOOL_DIRS, UNIX_BAZEL_SH,
    WINDOWS_DENIED_MARKER, WINDOWS_PASSTHROUGH, shim, shim_name,
};
pub use crate::evidence::{
    CoveredSource, check_coverage, coverage_sources, lint_counts, owned_prefixes,
    sources_from_json, verify_evidence,
};
pub use crate::isolation::{AclGroup, Isolation};
pub use crate::manifest::{
    Expect, HostPaths, Manifest, Net, WindowsRun, checked_dest, failure_probe_name, parse_manifest,
};
pub use crate::paths::{
    action_path, markers, miss_marker, msvc_denies_apply, network_evidence, sdk_candidates,
    shell_flag, tool_dirs, windows_bash, windows_msvc_denies, windows_passthrough,
    windows_tool_dirs,
};
pub use crate::probes::{
    ambient_tools, artifacts, built_query, capture, copy_latest_profile, leak_flags, leaks_build,
    leaks_build_host, leaks_build_windows, passwd_home, status_id, verdict, wasm_machine,
};
pub use crate::qualify::{
    isolation_check, lock_differs, preflight, qualify, source_tree, windows_own_run_accounts,
    windows_run_account,
};
pub use crate::session::{DxRun, Outcome, Probe, Session};
pub use crate::startup::{
    check_windows_sh, command_line_batches, declares_local_rule, detected_windows_sh,
    dx_startup_options, dx_windows_path, external_bzl, preflight_argv, qualification_root_for,
    quoted_len, refetch_candidates, remove_root, show_repo_rules,
};
pub use crate::workspace::{bazel_real, consumer_build, materialize, relocatable, rename_preset};
