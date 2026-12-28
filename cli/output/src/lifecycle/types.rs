use crate::diagnostics::Excerpt;
use core::ops::Add;
use dx_error::Location;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEvent {
    pub detail: String,
    pub hint: String,
    pub name: String,
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedFileEvent {
    pub owns: String,
    pub path: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyToolsEvent {
    pub capability: String,
    pub family: String,
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingsAcceptedEvent {
    pub accepted: u64,
    pub left: Vec<LeftCount>,
    pub tool: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftCount {
    pub count: u64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchmarkEvent {
    pub results: Vec<BenchmarkResult>,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchmarkResult {
    pub baseline: Option<f64>,
    pub delta_pct: Option<f64>,
    pub iterations: u64,
    pub mean: f64,
    pub name: String,
    pub stddev: f64,
    pub unit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFileEvent {
    pub base: Option<String>,
    pub edited: Option<bool>,
    pub file: String,
    pub patch: Option<String>,
    pub role: String,
    pub tool: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFindingEvent {
    pub after: String,
    pub before: String,
    pub file: String,
    pub hint: String,
    pub kind: String,
    pub line: usize,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotEvent {
    pub action: String,
    pub base: Option<String>,
    pub branch: Option<String>,
    pub disk_bytes: Option<u64>,
    pub holder: Option<String>,
    pub path: String,
    pub reason: Option<String>,
    pub server: bool,
    pub slot: Option<u32>,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageEvent {
    pub cell: String,
    pub collector: Option<String>,
    pub covered_lines: u64,
    pub dirty: bool,
    pub dx_version: String,
    pub eligible_files: u64,
    pub eligible_lines: u64,
    pub errors: u64,
    pub excluded_files: u64,
    pub excluded_lines: u64,
    pub minimum: Option<u32>,
    pub passed: bool,
    pub raw_lines: u64,
    pub sha: Option<String>,
    pub support_files: u64,
    pub unsupported_files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedLineCoverageEvent {
    pub base: String,
    pub covered_lines: u64,
    pub dx_version: String,
    pub eligible_lines: u64,
    pub merge_base: String,
    pub minimum: u32,
    pub result: String,
    pub uncovered: Vec<(String, u32)>,
    pub uninstrumented: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryEvent {
    pub cache_free_bytes: Option<u64>,
    pub disk_bytes: Option<u64>,
    pub disk_cache_bytes: Option<u64>,
    pub memory_available_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    pub server_rss: Vec<ServerRss>,
    pub servers: u64,
    pub servers_rss_bytes: u64,
    pub slots: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRss {
    pub pid: u32,
    pub rss_bytes: u64,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityEvent {
    pub availability: String,
    pub detail: String,
    pub effect: String,
    pub flags: Vec<String>,
    pub name: String,
    pub outputs: Vec<String>,
    pub passthrough: bool,
    pub reports: Vec<String>,
    pub scope_policy: String,
    pub source: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct GenerationDetail<'a> {
    pub fix: Option<(&'a str, &'a str)>,
    pub import: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub language: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailureFacts<'a> {
    pub cause: &'a str,
    pub excerpt: Option<&'a Excerpt>,
    pub location: Option<&'a Location>,
    pub next: Option<&'a str>,
    pub status: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestOutcome {
    pub artifacts_collected: u64,
    pub artifacts_invalid: u64,
    pub artifacts_missing: u64,
    pub attempt: Option<u32>,
    pub bazel_status: Option<String>,
    pub cached: Option<bool>,
    pub cases: Vec<TestCase>,
    pub cases_error: Option<u64>,
    pub cases_failed: Option<u64>,
    pub cases_omitted: u64,
    pub cases_skipped: Option<u64>,
    pub cases_total: Option<u64>,
    pub configuration: Option<String>,
    pub duration_millis: Option<u64>,
    pub evidence_complete: bool,
    pub log_path: Option<String>,
    pub log_tail: Option<String>,
    pub outcome: String,
    pub outputs_path: Option<String>,
    pub run: Option<u32>,
    pub shard: Option<u32>,
    pub size: Option<String>,
    pub superseded: bool,
    pub target: String,
    pub timeout_seconds: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestCase {
    pub classname: Option<String>,
    pub file: Option<String>,
    pub line: Option<u64>,
    pub message: Option<String>,
    pub name: String,
    pub outcome: String,
}

impl TestCase {
    pub(super) fn is_failing(&self) -> bool {
        self.outcome == "failed" || self.outcome == "error"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureRelated {
    pub applicability: Option<String>,
    pub column: Option<u64>,
    pub line: Option<u64>,
    pub message: String,
    pub path: Option<String>,
    pub replacement: Option<String>,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureDiagnostic {
    pub code: Option<String>,
    pub column: Option<u64>,
    pub line: Option<u64>,
    pub message: String,
    pub path: Option<String>,
    pub related: Vec<FailureRelated>,
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildFailureEvent {
    pub category: String,
    pub configuration: Option<String>,
    pub count: u64,
    pub diagnostics: Vec<FailureDiagnostic>,
    pub diagnostics_status: String,
    pub diagnostics_total: u64,
    pub exit_code: Option<i64>,
    pub message: Option<String>,
    pub mnemonic: Option<String>,
    pub primary_output: Option<String>,
    pub stage: String,
    pub target: Option<String>,
    pub target_kind: String,
    pub targets: Vec<String>,
    pub tool: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FinishedCounts {
    pub actions: Option<ActionCounts>,
    pub bes_url: Option<String>,
    pub changes: Option<[u64; 2]>,
    pub diagnostics: Option<[u64; 3]>,
    pub effects: Option<[u64; 2]>,
    pub findings: Option<FindingCounts>,
    pub phases: Vec<PhaseWall>,
    pub results_complete: Option<bool>,
    pub run_id: Option<String>,
    pub tests: Option<TestCounts>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PhaseWall {
    pub actions: Option<ActionCounts>,
    pub configured_targets: Option<u64>,
    pub critical_path_ms: Option<u64>,
    pub mnemonics: Vec<MnemonicCpu>,
    pub phase: String,
    pub wall_ms: u64,
}

impl PhaseWall {
    #[must_use]
    #[inline]
    pub const fn new(phase: String, wall_ms: u64, actions: Option<ActionCounts>) -> Self {
        Self {
            actions,
            configured_targets: None,
            critical_path_ms: None,
            mnemonics: Vec::new(),
            phase,
            wall_ms,
        }
    }

    #[must_use]
    #[inline]
    pub fn with_build(
        mut self,
        configured_targets: Option<u64>,
        critical_path_ms: Option<u64>,
        mnemonics: Vec<MnemonicCpu>,
    ) -> Self {
        self.configured_targets = configured_targets;
        self.critical_path_ms = critical_path_ms;
        self.mnemonics = mnemonics;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MnemonicCpu {
    pub cpu_ms: u64,
    pub executed: u64,
    pub mnemonic: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindingCounts {
    pub by_rule: BTreeMap<String, u64>,
    pub by_tool: BTreeMap<String, u64>,
    pub omitted: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionCounts {
    pub created: u64,
    pub disk: u64,
    pub executed: u64,
    pub local: u64,
    pub process_kinds: BTreeMap<String, u64>,
    pub process_total: u64,
    pub remote: u64,
}

impl Add for ActionCounts {
    type Output = Self;

    #[inline]
    fn add(self, rhs: Self) -> Self {
        let mut process_kinds = self.process_kinds;
        for (kind, count) in rhs.process_kinds {
            let seen = process_kinds.entry(kind).or_insert(0);
            *seen = seen.saturating_add(count);
        }
        Self {
            created: self.created.saturating_add(rhs.created),
            disk: self.disk.saturating_add(rhs.disk),
            executed: self.executed.saturating_add(rhs.executed),
            local: self.local.saturating_add(rhs.local),
            process_kinds,
            process_total: self.process_total.saturating_add(rhs.process_total),
            remote: self.remote.saturating_add(rhs.remote),
        }
    }
}

impl ActionCounts {
    #[must_use]
    #[inline]
    pub const fn cached(&self) -> u64 {
        self.disk
            .saturating_add(self.remote)
            .saturating_add(self.local)
    }

    #[must_use]
    #[inline]
    pub fn processes_line(&self) -> Option<String> {
        if self.process_total == 0 {
            return None;
        }
        let mut kinds: Vec<_> = self.process_kinds.iter().collect();
        let rank = |kind: &str| match kind {
            "disk cache hit" => 0u8,
            "remote cache hit" => 1,
            "internal" => 2,
            _ => 3,
        };
        kinds.sort_by_key(|entry| (rank(entry.0), entry.0.as_str()));
        let parts: Vec<String> = kinds
            .into_iter()
            .map(|(kind, count)| format!("{count} {kind}"))
            .collect();
        let noun = if self.process_total == 1 {
            "process"
        } else {
            "processes"
        };
        Some(format!(
            "{} {noun}: {}.",
            self.process_total,
            parts.join(", ")
        ))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TestCounts {
    pub cached: u64,
    pub failed: u64,
    pub no_cases: u64,
    pub passed: u64,
    pub skipped: u64,
}
