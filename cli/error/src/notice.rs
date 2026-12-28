use crate::code::ErrorCode;

macro_rules! notice_codes {
    ($($code:ident = $name:literal,)+) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum NoticeCode {
            $($code,)+
            Error(ErrorCode),
        }

        impl NoticeCode {
            const NOTICES: &'static [Self] = &[$(Self::$code,)+];

            #[inline]
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$code => $name,)+
                    Self::Error(code) => code.name(),
                }
            }
        }
    };
}

notice_codes! {
    AddDeclared = "add_declared",
    AncestorOwned = "ancestor_owned",
    AuditAccepted = "audit_accepted",
    AuditLicenseClean = "audit_license_clean",
    AuditNotChecked = "audit_not_checked",
    AuditSecurityClean = "audit_security_clean",
    BazelUnused = "bazel_unused",
    BranchTakenOver = "branch_taken_over",
    BuildEventsIncomplete = "build_events_incomplete",
    ChangesProposed = "changes_proposed",
    CleanRemoved = "clean_removed",
    CloudSlot = "cloud_slot",
    CommitNotConventional = "commit_not_conventional",
    ConfigReadersUnchecked = "config_readers_unchecked",
    CoverageEmpty = "coverage_empty",
    CoverageSources = "coverage_sources",
    DepNotice = "dep_notice",
    DeployDryRun = "deploy_dry_run",
    DeploySbom = "deploy_sbom",
    DeploySize = "deploy_size",
    DeployValidated = "deploy_validated",
    DiskLow = "disk_low",
    FilesUnchecked = "files_unchecked",
    FindingsTruncated = "findings_truncated",
    ForeignSchema = "foreign_schema",
    HolderGone = "holder_gone",
    HolderRenewed = "holder_renewed",
    IdeRefreshFailed = "ide_refresh_failed",
    IgnoredImport = "ignored_import",
    InitAbsent = "init_absent",
    InitImport = "init_import",
    InitNextStep = "init_next_step",
    InitPlanPartial = "init_plan_partial",
    LockCurrent = "lock_current",
    LockUpdated = "lock_updated",
    LostDeps = "lost_deps",
    MissingMain = "missing_main",
    NameTaken = "name_taken",
    NoReleaseDeployments = "no_release_deployments",
    OnlyTestRuns = "only_test_runs",
    OrphanProcessGroupStopped = "orphan_process_group_stopped",
    PatchUpstreamReleased = "patch_upstream_released",
    PruneFailed = "prune_failed",
    RemoteCacheFileUnread = "remote_cache_file_unread",
    RemoteCacheOff = "remote_cache_off",
    RemoveDeclared = "remove_declared",
    ScopeExcluded = "scope_excluded",
    SecurityVerified = "security_verified",
    SkippedFile = "skipped_file",
    SlotSkipped = "slot_skipped",
    SyncFailed = "sync_failed",
    TargetsSkipped = "targets_skipped",
    TestsFiltered = "tests_filtered",
    ThirdPartyFile = "third_party_file",
    TimingsReport = "timings_report",
    TimingsUnreadable = "timings_unreadable",
    ToolSkipped = "tool_skipped",
    UmbrellaPhaseFindings = "umbrella_phase_findings",
    UmbrellaPhaseSkipped = "umbrella_phase_skipped",
    UnreadableFile = "unreadable_file",
    UnreadableSources = "unreadable_sources",
    UnusedDirective = "unused_directive",
    UpdateMissing = "update_missing",
    UpdateNoChange = "update_no_change",
    UpdateOutdated = "update_outdated",
    UpdateOutdatedOverridden = "update_outdated_overridden",
    UpdateOutdatedUnknown = "update_outdated_unknown",
    UpdateOutdatedUnsupported = "update_outdated_unsupported",
    UpdatePr = "update_pr",
    UpdatePrSkipped = "update_pr_skipped",
    UpdateRecovery = "update_recovery",
    UpdateSetBlocked = "update_set_blocked",
    UpdateSetCurrent = "update_set_current",
    UpdateSetPinned = "update_set_pinned",
    UpdateSetSuccess = "update_set_success",
    UpdateUnchecked = "update_unchecked",
    UpdateUnused = "update_unused",
    UpdateWidened = "update_widened",
    Wiring = "wiring",
    WiringFailed = "wiring_failed",
    WiringPending = "wiring_pending",
    WorkspaceWithoutBenchmarks = "workspace_without_benchmarks",
    WorkspaceWithoutTests = "workspace_without_tests",
}

impl NoticeCode {
    #[inline]
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::NOTICES
            .iter()
            .copied()
            .find(|code| code.name() == name)
            .or_else(|| ErrorCode::parse(name).map(Self::Error))
    }
}

impl From<ErrorCode> for NoticeCode {
    #[inline]
    fn from(code: ErrorCode) -> Self {
        Self::Error(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_leads_back_to_its_own_code() {
        let errors = ErrorCode::ALL.iter().copied().map(NoticeCode::from);
        for code in NoticeCode::NOTICES.iter().copied().chain(errors) {
            assert_eq!(NoticeCode::parse(code.name()), Some(code));
        }
        assert_eq!(NoticeCode::parse("no_such_code"), None);
    }
}
