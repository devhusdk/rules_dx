/// The code update widened.
pub const CODE_UPDATE_WIDENED: &str = "update_widened";
/// The code update no change.
pub const CODE_UPDATE_NO_CHANGE: &str = "update_no_change";
/// The code add declared.
pub const CODE_ADD_DECLARED: &str = "add_declared";
/// The code update set success.
pub const CODE_UPDATE_SET_SUCCESS: &str = "update_set_success";
/// The code update set current.
pub const CODE_UPDATE_SET_CURRENT: &str = "update_set_current";
/// The code update set pinned.
pub const CODE_UPDATE_SET_PINNED: &str = "update_set_pinned";
/// The code update set blocked.
pub const CODE_UPDATE_SET_BLOCKED: &str = "update_set_blocked";
/// The code build events incomplete.
pub const CODE_BUILD_EVENTS_INCOMPLETE: &str = "build_events_incomplete";
/// The code changes proposed.
pub const CODE_CHANGES_PROPOSED: &str = "changes_proposed";
/// The code tool skipped.
pub const CODE_TOOL_SKIPPED: &str = "tool_skipped";
/// The code tests filtered.
pub const CODE_TESTS_FILTERED: &str = "tests_filtered";
/// The code targets skipped.
pub const CODE_TARGETS_SKIPPED: &str = "targets_skipped";
/// The code workspace without tests.
pub const CODE_WORKSPACE_WITHOUT_TESTS: &str = "workspace_without_tests";
/// The code init plan partial.
pub const CODE_INIT_PLAN_PARTIAL: &str = "init_plan_partial";
/// The code init absent.
pub const CODE_INIT_ABSENT: &str = "init_absent";
/// The code ide refresh failed.
pub const CODE_IDE_REFRESH_FAILED: &str = "ide_refresh_failed";
/// The code prune failed.
pub const CODE_PRUNE_FAILED: &str = "prune_failed";
/// The code sync failed.
pub const CODE_SYNC_FAILED: &str = "sync_failed";
/// The code umbrella phase skipped.
pub const CODE_UMBRELLA_PHASE_SKIPPED: &str = "umbrella_phase_skipped";
/// The code umbrella phase findings.
pub const CODE_UMBRELLA_PHASE_FINDINGS: &str = "umbrella_phase_findings";
/// The code commit not conventional.
pub const CODE_COMMIT_NOT_CONVENTIONAL: &str = "commit_not_conventional";
/// The code patch upstream released.
pub const CODE_PATCH_UPSTREAM_RELEASED: &str = "patch_upstream_released";
/// The code audit security clean.
pub const CODE_AUDIT_SECURITY_CLEAN: &str = "audit_security_clean";
/// The code audit license clean.
pub const CODE_AUDIT_LICENSE_CLEAN: &str = "audit_license_clean";
/// The code audit accepted.
pub const CODE_AUDIT_ACCEPTED: &str = "audit_accepted";
/// The code security verified.
pub const CODE_SECURITY_VERIFIED: &str = "security_verified";
/// The code dx cached.
pub const CODE_DX_CACHED: &str = "dx_cached";
/// The code dx not cached.
pub const CODE_DX_NOT_CACHED: &str = "dx_not_cached";

/// Implements audit clean code.
#[inline]
#[must_use]
pub const fn audit_clean_code(family: dx_audit::AuditFamily) -> &'static str {
    match family {
        dx_audit::AuditFamily::Security => CODE_AUDIT_SECURITY_CLEAN,
        dx_audit::AuditFamily::License => CODE_AUDIT_LICENSE_CLEAN,
    }
}
