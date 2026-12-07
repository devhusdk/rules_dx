use crate::diagnostics::Excerpt;
use crate::severity::Severity;
use crate::validation::{OutputError, check_correlation, check_path, parse_digest};
use core::ops::Add;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Error;
use std::io::Write;

/// The schema major.
pub const SCHEMA_MAJOR: u64 = 4;
/// The schema minor.
pub const SCHEMA_MINOR: u64 = 6;

/// The events.
pub const EVENTS: &[&str] = &[
    "build_failure",
    "capability",
    "change",
    "changed_line_coverage",
    "command_finished",
    "command_started",
    "config_file",
    "coverage",
    "diagnostic",
    "error",
    "init_plan",
    "notice",
    "operation",
    "owned_file",
    "phase_finished",
    "phase_started",
    "report",
    "selection",
    "slot",
    "status",
    "summary",
    "test_outcome",
    "tools",
];

const CHANGED_LINE_RESULTS: &[&str] = &[
    "pass",
    "fail",
    "not-applicable",
    "incomplete",
    "unavailable",
];

/// The failing case limit.
pub const FAILING_CASE_LIMIT: usize = 10;

/// The event message limit.
pub const EVENT_MESSAGE_LIMIT: usize = 1024;

/// The build failure record version.
pub const BUILD_FAILURE_RECORD_VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
/// The status event.
pub struct StatusEvent {
    /// The detail.
    pub detail: String,
    /// The hint.
    pub hint: String,
    /// The name.
    pub name: String,
    /// The severity.
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The owned file event.
pub struct OwnedFileEvent {
    /// The owns.
    pub owns: String,
    /// The path.
    pub path: String,
    /// The state.
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The family tools event.
pub struct FamilyToolsEvent {
    /// The capability.
    pub capability: String,
    /// The family.
    pub family: String,
    /// The tools.
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The config file event.
pub struct ConfigFileEvent {
    /// The base.
    pub base: Option<String>,
    /// The edited.
    pub edited: Option<bool>,
    /// The file.
    pub file: String,
    /// The patch.
    pub patch: Option<String>,
    /// The role.
    pub role: String,
    /// The tool.
    pub tool: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The plan finding event.
pub struct PlanFindingEvent {
    /// The after.
    pub after: String,
    /// The before.
    pub before: String,
    /// The file.
    pub file: String,
    /// The hint.
    pub hint: String,
    /// The kind.
    pub kind: String,
    /// The line.
    pub line: usize,
    /// The strength.
    pub strength: String,
    /// The subject.
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The slot event.
pub struct SlotEvent {
    /// The action.
    pub action: String,
    /// The base.
    pub base: Option<String>,
    /// The branch.
    pub branch: Option<String>,
    /// The disk bytes.
    pub disk_bytes: Option<u64>,
    /// The holder.
    pub holder: Option<String>,
    /// The path.
    pub path: String,
    /// The reason.
    pub reason: Option<String>,
    /// The server.
    pub server: bool,
    /// The slot.
    pub slot: Option<u32>,
    /// The state.
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The coverage event.
pub struct CoverageEvent {
    /// The cell.
    pub cell: String,
    /// The collector.
    pub collector: Option<String>,
    /// The covered lines.
    pub covered_lines: u64,
    /// The dirty.
    pub dirty: bool,
    /// The dx version.
    pub dx_version: String,
    /// The eligible files.
    pub eligible_files: u64,
    /// The eligible lines.
    pub eligible_lines: u64,
    /// The errors.
    pub errors: u64,
    /// The excluded files.
    pub excluded_files: u64,
    /// The excluded lines.
    pub excluded_lines: u64,
    /// The minimum.
    pub minimum: Option<u32>,
    /// The passed.
    pub passed: bool,
    /// The raw lines.
    pub raw_lines: u64,
    /// The sha.
    pub sha: Option<String>,
    /// The support files.
    pub support_files: u64,
    /// The unsupported files.
    pub unsupported_files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The changed line coverage event.
pub struct ChangedLineCoverageEvent {
    /// The base.
    pub base: String,
    /// The covered lines.
    pub covered_lines: u64,
    /// The dx version.
    pub dx_version: String,
    /// The eligible lines.
    pub eligible_lines: u64,
    /// The merge base.
    pub merge_base: String,
    /// The minimum.
    pub minimum: u32,
    /// The result.
    pub result: String,
    /// The uncovered.
    pub uncovered: Vec<(String, u32)>,
    /// The uninstrumented.
    pub uninstrumented: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The summary event.
pub struct SummaryEvent {
    /// The disk bytes.
    pub disk_bytes: Option<u64>,
    /// The disk cache bytes.
    pub disk_cache_bytes: Option<u64>,
    /// The servers.
    pub servers: u64,
    /// The servers rss bytes.
    pub servers_rss_bytes: u64,
    /// The slots.
    pub slots: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The capability event.
pub struct CapabilityEvent {
    /// The availability.
    pub availability: String,
    /// The detail.
    pub detail: String,
    /// The effect.
    pub effect: String,
    /// The flags.
    pub flags: Vec<String>,
    /// The name.
    pub name: String,
    /// The outputs.
    pub outputs: Vec<String>,
    /// The passthrough.
    pub passthrough: bool,
    /// The reports.
    pub reports: Vec<String>,
    /// The scope policy.
    pub scope_policy: String,
    /// The source.
    pub source: String,
}

#[derive(Debug, Clone, Copy, Default)]
/// The generation detail.
pub struct GenerationDetail<'a> {
    /// The fix.
    pub fix: Option<(&'a str, &'a str)>,
    /// The import.
    pub import: Option<&'a str>,
    /// The kind.
    pub kind: Option<&'a str>,
    /// The language.
    pub language: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The failure facts.
pub struct FailureFacts<'a> {
    /// The cause.
    pub cause: &'a str,
    /// The excerpt.
    pub excerpt: Option<&'a Excerpt>,
    /// The next.
    pub next: Option<&'a str>,
    /// The status.
    pub status: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The test outcome.
pub struct TestOutcome {
    /// The artifacts collected.
    pub artifacts_collected: u64,
    /// The artifacts invalid.
    pub artifacts_invalid: u64,
    /// The artifacts missing.
    pub artifacts_missing: u64,
    /// The attempt.
    pub attempt: Option<u32>,
    /// The cached.
    pub cached: Option<bool>,
    /// The cases.
    pub cases: Vec<TestCase>,
    /// The cases error.
    pub cases_error: Option<u64>,
    /// The cases failed.
    pub cases_failed: Option<u64>,
    /// The cases omitted.
    pub cases_omitted: u64,
    /// The cases skipped.
    pub cases_skipped: Option<u64>,
    /// The cases total.
    pub cases_total: Option<u64>,
    /// The configuration.
    pub configuration: Option<String>,
    /// The duration millis.
    pub duration_millis: Option<u64>,
    /// The evidence complete.
    pub evidence_complete: bool,
    /// The log path.
    pub log_path: Option<String>,
    /// The log tail.
    pub log_tail: Option<String>,
    /// The outcome.
    pub outcome: String,
    /// The outputs path.
    pub outputs_path: Option<String>,
    /// The run.
    pub run: Option<u32>,
    /// The shard.
    pub shard: Option<u32>,
    /// The status.
    pub status: Option<String>,
    /// The superseded.
    pub superseded: bool,
    /// The target.
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The test case.
pub struct TestCase {
    /// The classname.
    pub classname: Option<String>,
    /// The file.
    pub file: Option<String>,
    /// The line.
    pub line: Option<u64>,
    /// The message.
    pub message: Option<String>,
    /// The name.
    pub name: String,
    /// The outcome.
    pub outcome: String,
}

impl TestCase {
    fn is_failing(&self) -> bool {
        self.outcome == "failed" || self.outcome == "error"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The failure related.
pub struct FailureRelated {
    /// The applicability.
    pub applicability: Option<String>,
    /// The column.
    pub column: Option<u64>,
    /// The line.
    pub line: Option<u64>,
    /// The message.
    pub message: String,
    /// The path.
    pub path: Option<String>,
    /// The replacement.
    pub replacement: Option<String>,
    /// The role.
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The failure diagnostic.
pub struct FailureDiagnostic {
    /// The code.
    pub code: Option<String>,
    /// The column.
    pub column: Option<u64>,
    /// The line.
    pub line: Option<u64>,
    /// The message.
    pub message: String,
    /// The path.
    pub path: Option<String>,
    /// The related.
    pub related: Vec<FailureRelated>,
    /// The severity.
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The build failure event.
pub struct BuildFailureEvent {
    /// The category.
    pub category: String,
    /// The configuration.
    pub configuration: Option<String>,
    /// The count.
    pub count: u64,
    /// The diagnostics.
    pub diagnostics: Vec<FailureDiagnostic>,
    /// The diagnostics status.
    pub diagnostics_status: String,
    /// The diagnostics total.
    pub diagnostics_total: u64,
    /// The exit code.
    pub exit_code: Option<i64>,
    /// The message.
    pub message: Option<String>,
    /// The mnemonic.
    pub mnemonic: Option<String>,
    /// The primary output.
    pub primary_output: Option<String>,
    /// The stage.
    pub stage: String,
    /// The target.
    pub target: Option<String>,
    /// The target kind.
    pub target_kind: String,
    /// The targets.
    pub targets: Vec<String>,
    /// The tool.
    pub tool: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The finished counts.
pub struct FinishedCounts {
    /// The actions.
    pub actions: Option<ActionCounts>,
    /// The BES results URL of the first build that reported one.
    pub bes_url: Option<String>,
    /// The changes.
    pub changes: Option<[u64; 2]>,
    /// The diagnostics.
    pub diagnostics: Option<[u64; 3]>,
    /// The effects.
    pub effects: Option<[u64; 2]>,
    /// The findings.
    pub findings: Option<FindingCounts>,
    /// The wall time and process counts of each phase, in run order.
    pub phases: Vec<PhaseWall>,
    /// The results complete.
    pub results_complete: Option<bool>,
    /// The run id.
    pub run_id: Option<String>,
    /// The tests.
    pub tests: Option<TestCounts>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
/// The wall time of one phase of an umbrella command.
pub struct PhaseWall {
    /// The phase's own process counts.
    pub actions: Option<ActionCounts>,
    /// The phase label.
    pub phase: String,
    /// The wall time in milliseconds.
    pub wall_ms: u64,
}

impl PhaseWall {
    /// A phase that ran for `wall_ms`, with its own process counts when it ran a build.
    #[must_use]
    #[inline]
    pub const fn new(phase: String, wall_ms: u64, actions: Option<ActionCounts>) -> Self {
        Self {
            actions,
            phase,
            wall_ms,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The finding counts.
pub struct FindingCounts {
    /// The by rule.
    pub by_rule: BTreeMap<String, u64>,
    /// The by tool.
    pub by_tool: BTreeMap<String, u64>,
    /// The omitted.
    pub omitted: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The action counts.
pub struct ActionCounts {
    /// The created.
    pub created: u64,
    /// The disk.
    pub disk: u64,
    /// The executed.
    pub executed: u64,
    /// The local.
    pub local: u64,
    /// The process count by kind, as in Bazel's process summary line.
    pub process_kinds: BTreeMap<String, u64>,
    /// The total process count of Bazel's process summary line.
    pub process_total: u64,
    /// The remote.
    pub remote: u64,
}

impl Add for ActionCounts {
    type Output = Self;

    #[inline]
    fn add(self, other: Self) -> Self {
        let mut process_kinds = self.process_kinds;
        for (kind, count) in other.process_kinds {
            let seen = process_kinds.entry(kind).or_insert(0);
            *seen = seen.saturating_add(count);
        }
        Self {
            created: self.created.saturating_add(other.created),
            disk: self.disk.saturating_add(other.disk),
            executed: self.executed.saturating_add(other.executed),
            local: self.local.saturating_add(other.local),
            process_kinds,
            process_total: self.process_total.saturating_add(other.process_total),
            remote: self.remote.saturating_add(other.remote),
        }
    }
}

impl ActionCounts {
    #[must_use]
    /// Implements cached.
    #[inline]
    pub const fn cached(&self) -> u64 {
        self.disk
            .saturating_add(self.remote)
            .saturating_add(self.local)
    }

    #[must_use]
    /// Bazel's process summary line, such as `12 processes: 5 internal, 7 linux-sandbox.`.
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The test counts.
pub struct TestCounts {
    /// The cached.
    pub cached: u64,
    /// The failed.
    pub failed: u64,
    /// The no cases.
    pub no_cases: u64,
    /// The passed.
    pub passed: u64,
    /// The skipped.
    pub skipped: u64,
}

#[must_use]
/// Implements schema.
#[inline]
pub fn schema() -> Value {
    json!({"major": SCHEMA_MAJOR, "minor": SCHEMA_MINOR})
}

pub(crate) const fn nonempty(field: &'static str, value: &str) -> Result<(), OutputError> {
    if value.is_empty() {
        return Err(OutputError::EmptyField { field });
    }
    Ok(())
}

pub(crate) fn base(event: &str) -> serde_json::Map<String, Value> {
    debug_assert!(
        EVENTS.contains(&event),
        "{event} is not a registered NDJSON event"
    );
    let mut map = serde_json::Map::new();
    let _unused1 = map.insert("schema".to_owned(), schema());
    let _unused2 = map.insert("event".to_owned(), Value::String(event.to_owned()));
    map
}

/// Implements with correlation.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn with_correlation(event: Value, correlation: &str) -> Result<Value, OutputError> {
    check_correlation(correlation)?;
    match event {
        Value::Object(mut map) => {
            if !map.contains_key("schema") || !map.get("event").is_some_and(Value::is_string) {
                return Err(OutputError::NotAnEvent);
            }
            let _unused3 = map.insert(
                "correlation".to_owned(),
                Value::String(correlation.to_owned()),
            );
            Ok(Value::Object(map))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(OutputError::NotAnEvent)
        }
    }
}

/// Implements command started.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn command_started(command: &str, mode: &str) -> Result<Value, OutputError> {
    nonempty("command", command)?;
    if mode != "default" && mode != "check" {
        return Err(OutputError::BadCommandMode {
            value: mode.to_owned(),
        });
    }
    let mut map = base("command_started");
    let _unused4 = map.insert("command".to_owned(), Value::String(command.to_owned()));
    let _unused5 = map.insert("mode".to_owned(), Value::String(mode.to_owned()));
    Ok(Value::Object(map))
}

/// Implements quality started.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn quality_started(
    command: &str,
    mode: &str,
    unsafe_fixes: bool,
) -> Result<Value, OutputError> {
    let mut event = command_started(command, mode)?;
    if let (true, Some(fields)) = (unsafe_fixes, event.as_object_mut()) {
        let _unused6 = fields.insert("unsafe_fixes".to_owned(), Value::Bool(true));
    }
    Ok(event)
}

/// Implements nest phase event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn nest_phase_event(
    event: Value,
    command: &str,
    phase: &str,
    correlation: &str,
) -> Result<Value, OutputError> {
    nonempty("command", command)?;
    nonempty("phase", phase)?;
    let Value::Object(mut map) = event else {
        return Err(OutputError::NotAnEvent);
    };
    let name = match map.get("event").and_then(Value::as_str) {
        Some(name) if map.contains_key("schema") => name.to_owned(),
        _ => return Err(OutputError::NotAnEvent),
    };
    let renamed = match name.as_str() {
        "command_started" => Some("phase_started"),
        "command_finished" => Some("phase_finished"),
        "phase_started" | "phase_finished" => return Err(OutputError::NotAnEvent),
        _ => None,
    };
    if let Some(new_event) = renamed {
        let _unused7 = map.insert("event".to_owned(), Value::String(new_event.to_owned()));
        let _unused8 = map.insert("command".to_owned(), Value::String(command.to_owned()));
        let _unused9 = map.insert("phase".to_owned(), Value::String(phase.to_owned()));
    }
    with_correlation(Value::Object(map), correlation)
}

/// Implements read event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_event(line: &str) -> Result<Value, OutputError> {
    let value: Value = serde_json::from_str(line).map_err(|error| {
        tracing::debug!(%error, "NDJSON line is not JSON");
        OutputError::NotAnEvent
    })?;
    let Some(map) = value.as_object() else {
        return Err(OutputError::NotAnEvent);
    };
    if !map.get("event").is_some_and(Value::is_string) {
        return Err(OutputError::NotAnEvent);
    }
    let major = map.get("schema").and_then(|schema| schema.get("major"));
    let minor = map.get("schema").and_then(|schema| schema.get("minor"));
    match (major.and_then(Value::as_u64), minor.and_then(Value::as_u64)) {
        (Some(SCHEMA_MAJOR), Some(_)) => Ok(value),
        (Some(found_major), Some(found_minor)) => Err(OutputError::UnsupportedSchema {
            major: found_major,
            minor: found_minor,
        }),
        _ => Err(OutputError::NotAnEvent),
    }
}

/// Implements operation event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn operation_event(
    command: &str,
    phase: &str,
    scope: Option<&[String]>,
) -> Result<Value, OutputError> {
    nonempty("command", command)?;
    nonempty("phase", phase)?;
    let mut map = base("operation");
    let _unused10 = map.insert("command".to_owned(), Value::String(command.to_owned()));
    let _unused11 = map.insert("phase".to_owned(), Value::String(phase.to_owned()));
    if let Some(scope) = scope {
        let _unused12 = map.insert(
            "scope".to_owned(),
            Value::Array(
                scope
                    .iter()
                    .map(|item| Value::String(item.clone()))
                    .collect(),
            ),
        );
    }
    Ok(Value::Object(map))
}

/// Implements report event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn report_event(
    format: &str,
    path: &str,
    results_complete: bool,
) -> Result<Value, OutputError> {
    nonempty("format", format)?;
    nonempty("path", path)?;
    let mut map = base("report");
    let _unused13 = map.insert("format".to_owned(), Value::String(format.to_owned()));
    let _unused14 = map.insert("path".to_owned(), Value::String(path.to_owned()));
    let _unused15 = map.insert("results_complete".to_owned(), Value::Bool(results_complete));
    Ok(Value::Object(map))
}

/// Implements selection event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn selection_event(
    setup_id: &str,
    environment_id: &str,
    codegen_id: &str,
) -> Result<Value, OutputError> {
    let _unused16 = parse_digest("setup_id", setup_id)?;
    let _unused17 = parse_digest("environment_id", environment_id)?;
    let _unused18 = parse_digest("codegen_id", codegen_id)?;
    let mut map = base("selection");
    let _unused19 = map.insert("setup_id".to_owned(), Value::String(setup_id.to_owned()));
    let _unused20 = map.insert(
        "environment_id".to_owned(),
        Value::String(environment_id.to_owned()),
    );
    let _unused21 = map.insert(
        "codegen_id".to_owned(),
        Value::String(codegen_id.to_owned()),
    );
    Ok(Value::Object(map))
}

/// Implements status event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn status_event(check: &StatusEvent) -> Result<Value, OutputError> {
    nonempty("name", &check.name)?;
    let _unused22 = Severity::parse(&check.severity)?;
    nonempty("detail", &check.detail)?;
    nonempty("hint", &check.hint)?;
    let mut map = base("status");
    let _unused23 = map.insert("name".to_owned(), Value::String(check.name.clone()));
    let _unused24 = map.insert("severity".to_owned(), Value::String(check.severity.clone()));
    let _unused25 = map.insert("detail".to_owned(), Value::String(check.detail.clone()));
    let _unused26 = map.insert("hint".to_owned(), Value::String(check.hint.clone()));
    Ok(Value::Object(map))
}

/// Implements owned file event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn owned_file_event(file: &OwnedFileEvent) -> Result<Value, OutputError> {
    nonempty("path", &file.path)?;
    nonempty("owns", &file.owns)?;
    nonempty("state", &file.state)?;
    let mut map = base("owned_file");
    let _unused27 = map.insert("path".to_owned(), Value::String(file.path.clone()));
    let _unused28 = map.insert("owns".to_owned(), Value::String(file.owns.clone()));
    let _unused29 = map.insert("state".to_owned(), Value::String(file.state.clone()));
    Ok(Value::Object(map))
}

/// Implements family tools event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn family_tools_event(entry: &FamilyToolsEvent) -> Result<Value, OutputError> {
    nonempty("family", &entry.family)?;
    nonempty("capability", &entry.capability)?;
    let mut map = base("tools");
    let _unused30 = map.insert("family".to_owned(), Value::String(entry.family.clone()));
    let _unused31 = map.insert(
        "capability".to_owned(),
        Value::String(entry.capability.clone()),
    );
    let _unused32 = map.insert(
        "tools".to_owned(),
        Value::Array(entry.tools.iter().cloned().map(Value::String).collect()),
    );
    Ok(Value::Object(map))
}

/// Implements config file event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn config_file_event(file: &ConfigFileEvent) -> Result<Value, OutputError> {
    nonempty("tool", &file.tool)?;
    nonempty("file", &file.file)?;
    nonempty("role", &file.role)?;
    let mut map = base("config_file");
    let _unused33 = map.insert("tool".to_owned(), Value::String(file.tool.clone()));
    let _unused34 = map.insert("file".to_owned(), Value::String(file.file.clone()));
    let _unused35 = map.insert("role".to_owned(), Value::String(file.role.clone()));
    if let Some(base) = file.base.as_ref() {
        nonempty("base", base)?;
        let _unused36 = map.insert("base".to_owned(), Value::String(base.clone()));
    }
    if let Some(edited) = file.edited {
        let _unused37 = map.insert("edited".to_owned(), Value::Bool(edited));
    }
    if let Some(patch) = file.patch.as_ref() {
        let _unused38 = map.insert("patch".to_owned(), Value::String(patch.clone()));
    }
    Ok(Value::Object(map))
}

/// Implements init plan event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn init_plan_event(finding: &PlanFindingEvent) -> Result<Value, OutputError> {
    nonempty("kind", &finding.kind)?;
    nonempty("subject", &finding.subject)?;
    nonempty("before", &finding.before)?;
    nonempty("after", &finding.after)?;
    nonempty("file", &finding.file)?;
    nonempty("hint", &finding.hint)?;
    if finding.strength != "hard" && finding.strength != "advisory" {
        return Err(OutputError::BadValue {
            field: "init_plan strength",
            value: finding.strength.clone(),
        });
    }
    let mut map = base("init_plan");
    for (key, value) in [
        ("kind", &finding.kind),
        ("subject", &finding.subject),
        ("before", &finding.before),
        ("after", &finding.after),
        ("path", &finding.file),
        ("hint", &finding.hint),
        ("strength", &finding.strength),
    ] {
        let _unused39 = map.insert(key.to_owned(), Value::String(value.clone()));
    }
    if finding.line > 0 {
        let _unused40 = map.insert("line".to_owned(), Value::from(finding.line as u64));
    }
    Ok(Value::Object(map))
}

/// Implements slot event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn slot_event(slot: &SlotEvent) -> Result<Value, OutputError> {
    nonempty("action", &slot.action)?;
    nonempty("path", &slot.path)?;
    nonempty("state", &slot.state)?;
    let mut map = base("slot");
    let _unused41 = map.insert("action".to_owned(), Value::String(slot.action.clone()));
    let _unused42 = map.insert("path".to_owned(), Value::String(slot.path.clone()));
    if let Some(number) = slot.slot {
        let _unused43 = map.insert("slot".to_owned(), Value::from(number));
    }
    if let Some(branch) = slot.branch.as_ref() {
        let _unused44 = map.insert("branch".to_owned(), Value::String(branch.clone()));
    }
    if let Some(holder) = slot.holder.as_ref() {
        let _unused45 = map.insert("holder".to_owned(), Value::String(holder.clone()));
    }
    let _unused46 = map.insert("state".to_owned(), Value::String(slot.state.clone()));
    if let Some(reason) = slot.reason.as_ref() {
        let _unused47 = map.insert("reason".to_owned(), Value::String(reason.clone()));
    }
    if let Some(base) = slot.base.as_ref() {
        let _unused48 = map.insert("base".to_owned(), Value::String(base.clone()));
    }
    let _unused49 = map.insert("server".to_owned(), Value::Bool(slot.server));
    if let Some(bytes) = slot.disk_bytes {
        let _unused50 = map.insert("disk_bytes".to_owned(), Value::from(bytes));
    }
    Ok(Value::Object(map))
}

/// Implements coverage event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn coverage_event(coverage: &CoverageEvent) -> Result<Value, OutputError> {
    nonempty("cell", &coverage.cell)?;
    nonempty("dx_version", &coverage.dx_version)?;
    let mut map = base("coverage");
    let _unused51 = map.insert("cell".to_owned(), Value::String(coverage.cell.clone()));
    for (key, value) in [
        ("covered_lines", coverage.covered_lines),
        ("eligible_lines", coverage.eligible_lines),
        ("raw_lines", coverage.raw_lines),
        ("excluded_lines", coverage.excluded_lines),
        ("eligible_files", coverage.eligible_files),
        ("support_files", coverage.support_files),
        ("excluded_files", coverage.excluded_files),
        ("unsupported_files", coverage.unsupported_files),
    ] {
        let _unused52 = map.insert(key.to_owned(), Value::from(value));
    }
    if let Some(minimum) = coverage.minimum {
        let _unused53 = map.insert("minimum".to_owned(), Value::from(minimum));
    }
    let _unused54 = map.insert(
        "result".to_owned(),
        Value::String(if coverage.passed { "pass" } else { "fail" }.to_owned()),
    );
    let _unused55 = map.insert("errors".to_owned(), Value::from(coverage.errors));
    let _unused56 = map.insert(
        "dx_version".to_owned(),
        Value::String(coverage.dx_version.clone()),
    );
    if let Some(sha) = coverage.sha.as_ref() {
        let _unused57 = map.insert("sha".to_owned(), Value::String(sha.clone()));
        let _unused58 = map.insert("dirty".to_owned(), Value::Bool(coverage.dirty));
    }
    if let Some(collector) = coverage.collector.as_ref() {
        let _unused59 = map.insert("collector".to_owned(), Value::String(collector.clone()));
    }
    Ok(Value::Object(map))
}

/// Implements changed line coverage event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn changed_line_coverage_event(gate: &ChangedLineCoverageEvent) -> Result<Value, OutputError> {
    nonempty("dx_version", &gate.dx_version)?;
    if !CHANGED_LINE_RESULTS.contains(&gate.result.as_str()) {
        return Err(OutputError::BadValue {
            field: "changed_line_coverage result",
            value: gate.result.clone(),
        });
    }
    if gate.minimum > 100 {
        return Err(OutputError::BadValue {
            field: "changed_line_coverage minimum",
            value: gate.minimum.to_string(),
        });
    }
    if gate.covered_lines > gate.eligible_lines {
        return Err(OutputError::BadValue {
            field: "changed_line_coverage covered_lines",
            value: gate.covered_lines.to_string(),
        });
    }
    let mut map = base("changed_line_coverage");
    let _unused60 = map.insert("base".to_owned(), Value::String(gate.base.clone()));
    let _unused61 = map.insert(
        "merge_base".to_owned(),
        Value::String(gate.merge_base.clone()),
    );
    let _unused62 = map.insert("minimum".to_owned(), Value::from(gate.minimum));
    let _unused63 = map.insert("covered_lines".to_owned(), Value::from(gate.covered_lines));
    let _unused64 = map.insert(
        "eligible_lines".to_owned(),
        Value::from(gate.eligible_lines),
    );
    let mut uncovered = Vec::with_capacity(gate.uncovered.len());
    for &(ref path, line) in &gate.uncovered {
        nonempty("uncovered path", path)?;
        uncovered.push(json!({"path": path, "line": line}));
    }
    let _unused65 = map.insert("uncovered".to_owned(), Value::Array(uncovered));
    for path in &gate.uninstrumented {
        nonempty("uninstrumented path", path)?;
    }
    let _unused66 = map.insert("uninstrumented".to_owned(), json!(gate.uninstrumented));
    let _unused67 = map.insert("result".to_owned(), Value::String(gate.result.clone()));
    let _unused68 = map.insert(
        "dx_version".to_owned(),
        Value::String(gate.dx_version.clone()),
    );
    Ok(Value::Object(map))
}

#[must_use]
/// Implements summary event.
#[inline]
pub fn summary_event(summary: &SummaryEvent) -> Value {
    let mut map = base("summary");
    let _unused69 = map.insert("slots".to_owned(), Value::from(summary.slots));
    let _unused70 = map.insert("servers".to_owned(), Value::from(summary.servers));
    let _unused71 = map.insert(
        "servers_rss_bytes".to_owned(),
        Value::from(summary.servers_rss_bytes),
    );
    if let Some(bytes) = summary.disk_bytes {
        let _unused72 = map.insert("disk_bytes".to_owned(), Value::from(bytes));
    }
    if let Some(bytes) = summary.disk_cache_bytes {
        let _unused73 = map.insert("disk_cache_bytes".to_owned(), Value::from(bytes));
    }
    Value::Object(map)
}

#[must_use]
/// Implements capability value.
#[inline]
pub fn capability_value(capability: &CapabilityEvent) -> Value {
    let mut map = base("capability");
    let _unused74 = map.insert("name".to_owned(), Value::String(capability.name.clone()));
    let _unused75 = map.insert(
        "source".to_owned(),
        Value::String(capability.source.clone()),
    );
    let _unused76 = map.insert(
        "availability".to_owned(),
        Value::String(capability.availability.clone()),
    );
    let _unused77 = map.insert(
        "detail".to_owned(),
        Value::String(capability.detail.clone()),
    );
    let _unused78 = map.insert(
        "flags".to_owned(),
        Value::Array(
            capability
                .flags
                .iter()
                .map(|flag| Value::String(flag.clone()))
                .collect(),
        ),
    );
    let _unused79 = map.insert(
        "outputs".to_owned(),
        Value::Array(
            capability
                .outputs
                .iter()
                .map(|mode| Value::String(mode.clone()))
                .collect(),
        ),
    );
    let _unused80 = map.insert(
        "reports".to_owned(),
        Value::Array(
            capability
                .reports
                .iter()
                .map(|format| Value::String(format.clone()))
                .collect(),
        ),
    );
    let _unused81 = map.insert(
        "scope_policy".to_owned(),
        Value::String(capability.scope_policy.clone()),
    );
    let _unused82 = map.insert(
        "effect".to_owned(),
        Value::String(capability.effect.clone()),
    );
    let _unused83 = map.insert(
        "passthrough".to_owned(),
        Value::Bool(capability.passthrough),
    );
    Value::Object(map)
}

/// Implements capability event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn capability_event(capability: &CapabilityEvent) -> Result<Value, OutputError> {
    nonempty("name", &capability.name)?;
    match capability.source.as_str() {
        "cli-grammar" | "workspace-record" | "unobserved" => {}
        _ => {
            return Err(OutputError::BadSource {
                value: capability.source.clone(),
            });
        }
    }
    match capability.availability.as_str() {
        "available" | "unavailable" | "unknown" => {}
        _ => {
            return Err(OutputError::BadAvailability {
                value: capability.availability.clone(),
            });
        }
    }
    nonempty("detail", &capability.detail)?;
    nonempty("scope_policy", &capability.scope_policy)?;
    nonempty("effect", &capability.effect)?;
    Ok(capability_value(capability))
}

/// Implements error event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn error_event(
    code: &str,
    message: &str,
    path: Option<&str>,
    flag: Option<&str>,
    phase: Option<&str>,
) -> Result<Value, OutputError> {
    error_map(code, message, path, flag, phase).map(Value::Object)
}

/// Implements generation error event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn generation_error_event(
    code: &str,
    message: &str,
    path: Option<&str>,
    phase: Option<&str>,
    detail: &GenerationDetail<'_>,
) -> Result<Value, OutputError> {
    let mut map = error_map(code, message, path, None, phase)?;
    if !detail.language.is_empty() {
        let _unused84 = map.insert(
            "language".to_owned(),
            Value::String(detail.language.to_owned()),
        );
    }
    if let Some(kind) = detail.kind {
        let _unused85 = map.insert("kind".to_owned(), Value::String(kind.to_owned()));
    }
    if let Some(import) = detail.import {
        let _unused86 = map.insert("import".to_owned(), Value::String(import.to_owned()));
    }
    if let Some((file, directive)) = detail.fix {
        let _unused87 = map.insert(
            "fix".to_owned(),
            serde_json::json!({ "file": file, "directive": directive }),
        );
    }
    Ok(Value::Object(map))
}

fn error_map(
    code: &str,
    message: &str,
    path: Option<&str>,
    flag: Option<&str>,
    phase: Option<&str>,
) -> Result<serde_json::Map<String, Value>, OutputError> {
    nonempty("code", code)?;
    nonempty("message", message)?;
    if let Some(path_text) = path {
        check_path(path_text)?;
    }
    if let Some(flag_text) = flag {
        nonempty("flag", flag_text)?;
    }
    if let Some(ph) = phase {
        nonempty("phase", ph)?;
    }
    let mut map = base("error");
    let _unused88 = map.insert("code".to_owned(), Value::String(code.to_owned()));
    let _unused89 = map.insert("message".to_owned(), Value::String(message.to_owned()));
    if let Some(path_text) = path {
        let _unused90 = map.insert("path".to_owned(), Value::String(path_text.to_owned()));
    }
    if let Some(flag_text) = flag {
        let _unused91 = map.insert("flag".to_owned(), Value::String(flag_text.to_owned()));
    }
    if let Some(ph) = phase {
        let _unused92 = map.insert("phase".to_owned(), Value::String(ph.to_owned()));
    }
    Ok(map)
}

/// Implements failure event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn failure_event(
    code: &str,
    message: &str,
    phase: Option<&str>,
    facts: &FailureFacts<'_>,
) -> Result<Value, OutputError> {
    nonempty("cause", facts.cause)?;
    let mut map = error_map(code, message, None, None, phase)?;
    let _unused93 = map.insert("cause".to_owned(), Value::String(facts.cause.to_owned()));
    if let Some(status) = facts.status {
        let _unused94 = map.insert("status".to_owned(), Value::from(status));
    }
    if let Some(excerpt) = facts.excerpt {
        let _unused95 = map.insert("excerpt".to_owned(), Value::String(excerpt.text.clone()));
        let _unused96 = map.insert("truncated".to_owned(), Value::Bool(excerpt.truncated));
    }
    if let Some(next) = facts.next {
        nonempty("next", next)?;
        let _unused97 = map.insert("next".to_owned(), Value::String(next.to_owned()));
    }
    Ok(Value::Object(map))
}

fn opt_str(map: &mut serde_json::Map<String, Value>, field: &str, value: Option<&String>) {
    if let Some(text) = value {
        let _unused98 = map.insert(field.to_owned(), Value::String(text.clone()));
    }
}

fn opt_u64(map: &mut serde_json::Map<String, Value>, field: &str, value: Option<u64>) {
    if let Some(number) = value {
        let _unused99 = map.insert(field.to_owned(), Value::from(number));
    }
}

fn cut(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    (0..=limit)
        .rev()
        .find_map(|end| text.get(..end))
        .unwrap_or_default()
}

fn case_value(case: &TestCase, message_limit: usize) -> Value {
    let mut map = serde_json::Map::new();
    opt_str(&mut map, "classname", case.classname.as_ref());
    let _unused100 = map.insert("name".to_owned(), Value::String(case.name.clone()));
    let _unused101 = map.insert("outcome".to_owned(), Value::String(case.outcome.clone()));
    opt_str(&mut map, "file", case.file.as_ref());
    opt_u64(&mut map, "line", case.line.filter(|line| *line > 0));
    if let Some(message) = case.message.as_ref() {
        let _unused102 = map.insert(
            "message".to_owned(),
            Value::String(cut(message, message_limit).to_owned()),
        );
    }
    Value::Object(map)
}

fn outcome_fields(
    map: &mut serde_json::Map<String, Value>,
    outcome: &TestOutcome,
) -> Result<(), OutputError> {
    nonempty("target", &outcome.target)?;
    nonempty("outcome", &outcome.outcome)?;
    let _unused103 = map.insert("target".to_owned(), Value::String(outcome.target.clone()));
    opt_str(map, "configuration", outcome.configuration.as_ref());
    let _unused104 = map.insert("outcome".to_owned(), Value::String(outcome.outcome.clone()));
    opt_str(map, "bazel_status", outcome.status.as_ref());
    if let Some(cached) = outcome.cached {
        let _unused105 = map.insert("cached".to_owned(), Value::Bool(cached));
    }
    opt_u64(map, "run", outcome.run.map(u64::from));
    opt_u64(map, "shard", outcome.shard.map(u64::from));
    opt_u64(map, "attempt", outcome.attempt.map(u64::from));
    if outcome.superseded {
        let _unused106 = map.insert("final".to_owned(), Value::Bool(false));
    }
    opt_u64(map, "duration_millis", outcome.duration_millis);
    opt_u64(map, "cases_total", outcome.cases_total);
    opt_u64(map, "cases_failed", outcome.cases_failed.filter(|n| *n > 0));
    opt_u64(map, "cases_error", outcome.cases_error.filter(|n| *n > 0));
    opt_u64(
        map,
        "cases_skipped",
        outcome.cases_skipped.filter(|n| *n > 0),
    );
    let mut artifacts = serde_json::Map::new();
    if outcome.artifacts_missing > 0 {
        let _unused107 =
            artifacts.insert("missing".to_owned(), Value::from(outcome.artifacts_missing));
    }
    if outcome.artifacts_invalid > 0 {
        let _unused108 =
            artifacts.insert("invalid".to_owned(), Value::from(outcome.artifacts_invalid));
    }
    if !artifacts.is_empty() {
        let _unused109 = map.insert("artifacts".to_owned(), Value::Object(artifacts));
    }
    if outcome.cases_omitted > 0 {
        let _unused110 = map.insert(
            "cases_omitted".to_owned(),
            Value::from(outcome.cases_omitted),
        );
    }
    if !outcome.evidence_complete {
        let _unused111 = map.insert("evidence_complete".to_owned(), Value::Bool(false));
    }
    Ok(())
}

/// Implements test outcome event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn test_outcome_event(outcome: &TestOutcome) -> Result<Value, OutputError> {
    let mut map = base("test_outcome");
    outcome_fields(&mut map, outcome)?;
    let failing: Vec<&TestCase> = outcome
        .cases
        .iter()
        .filter(|item| item.is_failing())
        .collect();
    if !failing.is_empty() {
        let _unused112 = map.insert(
            "failing_cases".to_owned(),
            Value::Array(
                failing
                    .iter()
                    .take(FAILING_CASE_LIMIT)
                    .map(|case| case_value(case, EVENT_MESSAGE_LIMIT))
                    .collect(),
            ),
        );
        if failing.len() > FAILING_CASE_LIMIT {
            let _unused113 = map.insert(
                "failing_cases_omitted".to_owned(),
                Value::from(failing.len() - FAILING_CASE_LIMIT),
            );
        }
    }
    opt_str(&mut map, "log_path", outcome.log_path.as_ref());
    opt_str(&mut map, "log_tail", outcome.log_tail.as_ref());
    opt_str(&mut map, "outputs_path", outcome.outputs_path.as_ref());
    Ok(Value::Object(map))
}

/// Implements test result record.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn test_result_record(outcome: &TestOutcome) -> Result<Value, OutputError> {
    let mut map = serde_json::Map::new();
    outcome_fields(&mut map, outcome)?;
    if !outcome.cases.is_empty() {
        let _unused114 = map.insert(
            "cases".to_owned(),
            Value::Array(
                outcome
                    .cases
                    .iter()
                    .map(|case| case_value(case, usize::MAX))
                    .collect(),
            ),
        );
    }
    opt_str(&mut map, "log_path", outcome.log_path.as_ref());
    opt_str(&mut map, "outputs_path", outcome.outputs_path.as_ref());
    Ok(Value::Object(map))
}

fn known(value: Option<&String>) -> Value {
    Value::String(value.cloned().unwrap_or_else(|| "unknown".to_owned()))
}

/// Implements build failure event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn build_failure_event(failure: &BuildFailureEvent) -> Result<Value, OutputError> {
    nonempty("stage", &failure.stage)?;
    nonempty("category", &failure.category)?;
    nonempty("target_kind", &failure.target_kind)?;
    nonempty("diagnostics_status", &failure.diagnostics_status)?;
    let mut map = base("build_failure");
    let _unused115 = map.insert(
        "record_version".to_owned(),
        Value::from(BUILD_FAILURE_RECORD_VERSION),
    );
    let _unused116 = map.insert("target".to_owned(), known(failure.target.as_ref()));
    let _unused117 = map.insert(
        "configuration".to_owned(),
        known(failure.configuration.as_ref()),
    );
    let _unused118 = map.insert(
        "target_kind".to_owned(),
        Value::String(failure.target_kind.clone()),
    );
    let _unused119 = map.insert("stage".to_owned(), Value::String(failure.stage.clone()));
    let _unused120 = map.insert(
        "category".to_owned(),
        Value::String(failure.category.clone()),
    );
    let mut action = serde_json::Map::new();
    let _unused121 = action.insert("mnemonic".to_owned(), known(failure.mnemonic.as_ref()));
    let _unused122 = action.insert(
        "primary_output".to_owned(),
        known(failure.primary_output.as_ref()),
    );
    opt_i64(&mut action, "exit_code", failure.exit_code);
    let _unused123 = map.insert("action".to_owned(), Value::Object(action));
    let _unused124 = map.insert("tool".to_owned(), known(failure.tool.as_ref()));
    opt_str(&mut map, "message", failure.message.as_ref());
    if failure.count > 1 {
        let _unused125 = map.insert("count".to_owned(), Value::from(failure.count));
        if !failure.targets.is_empty() {
            let _unused126 = map.insert(
                "targets".to_owned(),
                Value::Array(failure.targets.iter().cloned().map(Value::String).collect()),
            );
        }
    }
    let items = failure
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let mut item = serde_json::Map::new();
            let _unused127 = item.insert(
                "severity".to_owned(),
                Value::String(diagnostic.severity.clone()),
            );
            opt_str(&mut item, "code", diagnostic.code.as_ref());
            let _unused128 = item.insert(
                "message".to_owned(),
                Value::String(diagnostic.message.clone()),
            );
            opt_str(&mut item, "path", diagnostic.path.as_ref());
            opt_u64(&mut item, "line", diagnostic.line);
            opt_u64(&mut item, "column", diagnostic.column);
            if !diagnostic.related.is_empty() {
                let related = diagnostic
                    .related
                    .iter()
                    .map(related_value)
                    .collect::<Result<Vec<_>, _>>()?;
                let _unused129 = item.insert("related".to_owned(), Value::Array(related));
            }
            Ok(Value::Object(item))
        })
        .collect::<Result<Vec<Value>, OutputError>>()?;
    let _unused130 = map.insert(
        "diagnostics".to_owned(),
        json!({
            "status": failure.diagnostics_status,
            "total": failure.diagnostics_total,
            "items": items,
        }),
    );
    Ok(Value::Object(map))
}

fn related_value(related: &FailureRelated) -> Result<Value, OutputError> {
    nonempty("related.role", &related.role)?;
    nonempty("related.message", &related.message)?;
    let mut item = serde_json::Map::new();
    let _unused131 = item.insert("role".to_owned(), Value::String(related.role.clone()));
    let _unused132 = item.insert("message".to_owned(), Value::String(related.message.clone()));
    opt_str(&mut item, "path", related.path.as_ref());
    opt_u64(&mut item, "line", related.line);
    opt_u64(&mut item, "column", related.column);
    opt_str(&mut item, "replacement", related.replacement.as_ref());
    opt_str(&mut item, "applicability", related.applicability.as_ref());
    Ok(Value::Object(item))
}

fn opt_i64(map: &mut serde_json::Map<String, Value>, field: &str, value: Option<i64>) {
    if let Some(number) = value {
        let _unused133 = map.insert(field.to_owned(), Value::from(number));
    }
}

#[must_use]
/// Implements command finished.
#[inline]
pub fn command_finished(exit_code: i32, counts: &FinishedCounts) -> Value {
    let mut map = base("command_finished");
    let _unused134 = map.insert("exit_code".to_owned(), Value::from(exit_code));
    let _unused135 = map.insert(
        "status".to_owned(),
        Value::from(if exit_code == 0i32 { "ok" } else { "failed" }),
    );
    if let Some(results_complete) = counts.results_complete {
        let _unused136 = map.insert("results_complete".to_owned(), Value::Bool(results_complete));
    }
    if let Some(run_id) = counts.run_id.as_ref() {
        let _unused137 = map.insert("run_id".to_owned(), Value::from(run_id.as_str()));
    }
    if let Some([info, warning, error]) = counts.diagnostics {
        let _unused138 = map.insert(
            "diagnostics".to_owned(),
            json!({"info": info, "warning": warning, "error": error}),
        );
    }
    if let Some(findings) = counts.findings.as_ref() {
        let _unused139 = map.insert(
            "findings".to_owned(),
            json!({"omitted": findings.omitted, "by_tool": findings.by_tool, "by_rule": findings.by_rule}),
        );
    }
    if counts.changes.is_some() || counts.effects.is_some() {
        let [create, modify] = counts.changes.unwrap_or([0, 0]);
        let mut changes = serde_json::Map::new();
        let _unused140 = changes.insert("create".to_owned(), Value::from(create));
        let _unused141 = changes.insert("modify".to_owned(), Value::from(modify));
        if let Some([applied, refused]) = counts.effects {
            let _unused142 = changes.insert("applied".to_owned(), Value::from(applied));
            let _unused143 = changes.insert("refused".to_owned(), Value::from(refused));
        }
        let _unused144 = map.insert("changes".to_owned(), Value::Object(changes));
    }
    if let Some(tests) = counts.tests.as_ref() {
        let _unused145 = map.insert(
            "tests".to_owned(),
            json!({"passed": tests.passed, "failed": tests.failed, "cached": tests.cached, "no_cases": tests.no_cases, "skipped": tests.skipped}),
        );
    }
    if let Some(actions) = counts.actions.as_ref() {
        let _unused146 = map.insert("actions".to_owned(), actions_json(actions));
    }
    if let Some(url) = counts.bes_url.as_ref() {
        let _unused150 = map.insert("bes_url".to_owned(), Value::from(url.as_str()));
    }
    if !counts.phases.is_empty() {
        let phases: Vec<Value> = counts
            .phases
            .iter()
            .map(|phase| {
                let mut entry = json!({"phase": phase.phase, "wall_ms": phase.wall_ms});
                if let (Some(fields), Some(processes)) = (
                    entry.as_object_mut(),
                    phase.actions.as_ref().and_then(processes_json),
                ) {
                    let _unused151 = fields.insert("processes".to_owned(), processes);
                }
                entry
            })
            .collect();
        let _unused152 = map.insert("phases".to_owned(), Value::Array(phases));
    }
    Value::Object(map)
}

fn actions_json(actions: &ActionCounts) -> Value {
    let mut value = json!({"created": actions.created, "executed": actions.executed, "cache_hits": {"disk": actions.disk, "remote": actions.remote, "local": actions.local}});
    if let (Some(fields), Some(processes)) = (value.as_object_mut(), processes_json(actions)) {
        let _unused149 = fields.insert("processes".to_owned(), processes);
    }
    value
}

fn processes_json(actions: &ActionCounts) -> Option<Value> {
    (actions.process_total > 0)
        .then(|| json!({"total": actions.process_total, "by_kind": actions.process_kinds}))
}

/// Implements write event.
#[inline]
pub fn write_event(writer: &mut dyn Write, event: &Value) -> Result<(), OutputError> {
    let name = event
        .as_object()
        .filter(|map| map.contains_key("schema"))
        .and_then(|map| map.get("event"))
        .and_then(Value::as_str)
        .ok_or(OutputError::NotAnEvent)?;
    if !EVENTS.contains(&name) {
        return Err(OutputError::UnregisteredEvent {
            event: name.to_owned(),
        });
    }
    let mut buf =
        serde_json::to_vec(event).map_err(|error| OutputError::from(Error::from(error)))?;
    buf.push(b'\n');
    writer.write_all(&buf).map_err(OutputError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::Excerpt;
    use serde_json::Value;
    use std::io::Error;
    use std::io::ErrorKind;
    use std::io::Result;
    use std::io::Write;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn failure_events_carry_cause_status_and_excerpt() {
        let excerpt = Excerpt {
            text: "ERROR: boom".to_owned(),
            truncated: true,
        };
        let event = failure_event(
            "query_failed",
            "query failed",
            None,
            &FailureFacts {
                cause: "query",
                excerpt: Some(&excerpt),
                next: Some("free disk space."),
                status: Some(7i32),
            },
        )
        .expect("event");
        assert_eq!(event["event"], "error");
        assert_eq!(event["cause"], "query");
        assert_eq!(event["status"], 7u64);
        assert_eq!(event["excerpt"], "ERROR: boom");
        assert_eq!(event["truncated"], true);
        assert_eq!(event["next"], "free disk space.");
        let bare = failure_event(
            "invalid_scope",
            "bad scope",
            Some("resolve"),
            &FailureFacts {
                cause: "input",
                excerpt: None,
                next: None,
                status: None,
            },
        )
        .expect("event");
        assert_eq!(bare["phase"], "resolve");
        assert!(bare.get("status").is_none());
        assert!(bare.get("excerpt").is_none());
        assert!(bare.get("truncated").is_none());
        assert!(bare.get("next").is_none());
        assert!(
            failure_event(
                "x",
                "y",
                None,
                &FailureFacts {
                    cause: "",
                    excerpt: None,
                    next: None,
                    status: None,
                }
            )
            .is_err()
        );
    }

    #[test]
    fn command_started_shape() {
        let event = command_started("lint", "default").expect("started");
        assert_eq!(event["event"], Value::String("command_started".to_owned()));
        assert_eq!(event["schema"], schema());
        assert_eq!(event["mode"], Value::String("default".to_owned()));
        assert!(event.get("dry_run").is_none());
        let _error1 = command_started("lint", "fancy").expect_err("expected an error");
    }

    #[test]
    fn quality_started_records_unsafe_fixes_only_when_set() {
        assert_eq!(
            quality_started("lint", "default", false).expect("started"),
            command_started("lint", "default").expect("started")
        );
        let event = quality_started("lint", "default", true).expect("started");
        assert_eq!(event["unsafe_fixes"], Value::Bool(true));
        let _error2 = quality_started("lint", "fancy", true).expect_err("expected an error");
    }

    #[test]
    fn operation_scope_omitted_before_resolution() {
        let event = operation_event("lint", "resolve", None).expect("op");
        assert!(event.get("scope").is_none());
        let scope = vec!["//src/auth/...".to_owned()];
        let scoped = operation_event("lint", "execute", Some(&scope)).expect("op");
        assert_eq!(
            scoped["scope"][0],
            Value::String("//src/auth/...".to_owned())
        );
    }

    #[test]
    fn report_event_shape() {
        let event = report_event("sarif", "out.sarif", true).expect("report");
        assert_eq!(event["event"], Value::String("report".to_owned()));
        assert_eq!(event["format"], Value::String("sarif".to_owned()));
        assert_eq!(event["results_complete"], Value::Bool(true));
        let _error3 = report_event("", "out.sarif", true).expect_err("expected an error");
        let _error4 = report_event("sarif", "", true).expect_err("expected an error");
    }

    #[test]
    fn selection_event_shape() {
        let event = selection_event(DIGEST, DIGEST, DIGEST).expect("selection");
        assert_eq!(event["event"], Value::String("selection".to_owned()));
        assert_eq!(event["setup_id"], Value::String(DIGEST.to_owned()));
        let _error5 = selection_event("nope", DIGEST, DIGEST).expect_err("expected an error");
        let _error6 = selection_event(DIGEST, DIGEST, "nope").expect_err("expected an error");
    }

    #[test]
    fn error_event_never_carries_values() {
        let event = error_event(
            "conflicting_option",
            "keeps going",
            None,
            Some("--keep_going"),
            None,
        )
        .expect("error");
        assert_eq!(event["flag"], Value::String("--keep_going".to_owned()));
        assert!(event.get("path").is_none());
    }

    #[test]
    fn generation_error_event_carries_kind_import_and_fix() {
        let detail = GenerationDetail {
            fix: Some(("app/BUILD.bazel", "# gazelle:dx_ignore_import py x")),
            import: Some("x"),
            kind: Some("unresolved_import"),
            language: "py",
        };
        let event = generation_error_event(
            "generation_failed",
            "m",
            Some("app"),
            Some("execute"),
            &detail,
        )
        .expect("error");
        assert_eq!(event["language"], "py");
        assert_eq!(event["kind"], "unresolved_import");
        assert_eq!(event["import"], "x");
        assert_eq!(event["fix"]["file"], "app/BUILD.bazel");
        assert_eq!(event["fix"]["directive"], "# gazelle:dx_ignore_import py x");
        let bare = generation_error_event(
            "generation_failed",
            "m",
            None,
            None,
            &GenerationDetail::default(),
        )
        .expect("error");
        assert!(bare.get("kind").is_none() && bare.get("fix").is_none());
    }

    #[test]
    fn error_event_carries_optional_fields() {
        let event = error_event(
            "bazel_failed",
            "build broke",
            Some("src/app.py"),
            None,
            Some("execute"),
        )
        .expect("error");
        assert_eq!(event["path"], Value::String("src/app.py".to_owned()));
        assert_eq!(event["phase"], Value::String("execute".to_owned()));
        assert!(event.get("flag").is_none());
        let _error7 = error_event("", "m", None, None, None).expect_err("expected an error");
        let _error8 = error_event("c", "", None, None, None).expect_err("expected an error");
        let _error9 =
            error_event("c", "m", Some("/abs"), None, None).expect_err("expected an error");
        let _error10 = error_event("c", "m", None, Some(""), None).expect_err("expected an error");
        let _error11 = error_event("c", "m", None, None, Some("")).expect_err("expected an error");
    }

    #[test]
    fn finished_counts_render_exactly() {
        let counts = FinishedCounts {
            actions: None,
            changes: Some([0, 2]),
            diagnostics: Some([0, 3, 1]),
            effects: Some([1, 1]),
            findings: None,
            results_complete: Some(true),
            run_id: Some("7-1-abc".to_owned()),
            tests: None,
            ..FinishedCounts::default()
        };
        let event = command_finished(1, &counts);
        assert_eq!(event["exit_code"], Value::from(1i32));
        assert_eq!(event["run_id"], Value::from("7-1-abc"));
        assert_eq!(event["diagnostics"]["warning"], Value::from(3u64));
        assert_eq!(
            event["changes"],
            serde_json::json!({"create": 0u64, "modify": 2u64, "applied": 1u64, "refused": 1u64})
        );
        assert!(event.get("mutations").is_none());
        let bare = command_finished(0, &FinishedCounts::default());
        assert!(bare.get("changes").is_none());
        assert!(bare.get("run_id").is_none());
    }

    #[test]
    fn command_finished_reports_action_counts() {
        let counts = FinishedCounts {
            actions: Some(ActionCounts {
                created: 9,
                disk: 1,
                executed: 4,
                local: 3,
                remote: 2,
                ..ActionCounts::default()
            }),
            ..FinishedCounts::default()
        };
        assert_eq!(
            command_finished(0, &counts)["actions"],
            serde_json::json!({"created": 9u64, "executed": 4u64, "cache_hits": {"disk": 1u64, "remote": 2u64, "local": 3u64}})
        );
        assert!(
            command_finished(0, &FinishedCounts::default())
                .get("actions")
                .is_none()
        );
        let sum = ActionCounts {
            created: 1,
            disk: 3,
            executed: 2,
            local: 5,
            remote: 4,
            ..ActionCounts::default()
        } + ActionCounts {
            created: 1,
            disk: 1,
            executed: 1,
            local: 1,
            remote: 1,
            ..ActionCounts::default()
        };
        assert_eq!(sum.executed, 3);
        assert_eq!(sum.cached(), 15);
    }

    #[test]
    fn processes_line_follows_bazel_order_and_sums_across_runs() {
        let kinds = |pairs: &[(&str, u64)]| {
            pairs
                .iter()
                .map(|pair| (pair.0.to_owned(), pair.1))
                .collect::<BTreeMap<_, _>>()
        };
        let first = ActionCounts {
            process_kinds: kinds(&[
                ("disk cache hit", 500),
                ("linux-sandbox", 400),
                ("worker", 34),
            ]),
            process_total: 934,
            ..ActionCounts::default()
        };
        assert_eq!(
            first.processes_line().as_deref(),
            Some("934 processes: 500 disk cache hit, 400 linux-sandbox, 34 worker.")
        );
        let second = ActionCounts {
            process_kinds: kinds(&[("internal", 6), ("worker", 6)]),
            process_total: 12,
            ..ActionCounts::default()
        };
        let sum = first + second;
        assert_eq!(
            sum.processes_line().as_deref(),
            Some("946 processes: 500 disk cache hit, 6 internal, 400 linux-sandbox, 40 worker.")
        );
        assert_eq!(ActionCounts::default().processes_line(), None);
        let single = ActionCounts {
            process_kinds: kinds(&[("internal", 1)]),
            process_total: 1,
            ..ActionCounts::default()
        };
        assert_eq!(
            single.processes_line().as_deref(),
            Some("1 process: 1 internal.")
        );
        let overlap = ActionCounts {
            process_kinds: kinds(&[
                ("internal", 1),
                ("linux-sandbox", 2),
                ("remote cache hit", 3),
            ]),
            process_total: 2,
            ..ActionCounts::default()
        };
        assert_eq!(
            overlap.processes_line().as_deref(),
            Some("2 processes: 3 remote cache hit, 1 internal, 2 linux-sandbox.")
        );
        let finished = FinishedCounts {
            actions: Some(sum),
            ..FinishedCounts::default()
        };
        assert_eq!(
            command_finished(0, &finished)["actions"]["processes"],
            serde_json::json!({"total": 946u64, "by_kind": {"disk cache hit": 500u64, "internal": 6u64, "linux-sandbox": 400u64, "worker": 40u64}})
        );
    }

    #[test]
    fn finished_renders_bes_url_and_phase_walls() {
        let counts = FinishedCounts {
            bes_url: Some("https://bes.example/invocation/abc".to_owned()),
            phases: vec![
                PhaseWall {
                    actions: Some(ActionCounts {
                        process_kinds: [("local".to_owned(), 2u64)].into(),
                        process_total: 2,
                        ..ActionCounts::default()
                    }),
                    phase: "test".to_owned(),
                    wall_ms: 134_000,
                },
                PhaseWall {
                    phase: "lint".to_owned(),
                    wall_ms: 5,
                    ..PhaseWall::default()
                },
            ],
            ..FinishedCounts::default()
        };
        let event = command_finished(0, &counts);
        assert_eq!(event["bes_url"], "https://bes.example/invocation/abc");
        assert_eq!(
            event["phases"],
            serde_json::json!([
                {"phase": "test", "wall_ms": 134_000u64, "processes": {"total": 2u64, "by_kind": {"local": 2u64}}},
                {"phase": "lint", "wall_ms": 5u64},
            ])
        );
        assert!(
            command_finished(0, &FinishedCounts::default())
                .get("phases")
                .is_none()
        );
    }

    #[test]
    fn finished_findings_render_exact_counts() {
        let mut findings = FindingCounts {
            omitted: 70,
            ..FindingCounts::default()
        };
        let _unused147 = findings.by_tool.insert("ruff".to_owned(), 120);
        let _unused148 = findings.by_rule.insert("E501".to_owned(), 120);
        let counts = FinishedCounts {
            findings: Some(findings),
            ..FinishedCounts::default()
        };
        let event = command_finished(1, &counts);
        assert_eq!(event["findings"]["omitted"], Value::from(70u64));
        assert_eq!(event["findings"]["by_tool"]["ruff"], Value::from(120u64));
        assert_eq!(event["findings"]["by_rule"]["E501"], Value::from(120u64));
    }

    #[test]
    fn finished_changes_render() {
        let counts = FinishedCounts {
            actions: None,
            changes: Some([1, 2]),
            diagnostics: None,
            effects: None,
            findings: None,
            results_complete: None,
            run_id: None,
            tests: None,
            ..FinishedCounts::default()
        };
        let event = command_finished(0, &counts);
        assert_eq!(event["changes"]["create"], Value::from(1u64));
        assert_eq!(event["changes"]["modify"], Value::from(2u64));
        assert!(event["changes"].get("applied").is_none());
        assert!(event.get("diagnostics").is_none());
    }

    #[test]
    fn writer_rejects_prose() {
        let mut buf = Vec::new();
        let event = command_started("lint", "default").expect("started");
        write_event(&mut buf, &event).expect("write");
        assert!(buf.ends_with(b"\n"));
        assert_eq!(buf.iter().filter(|item| **item == b'\n').count(), 1);
        let prose = Value::String("Running lint".to_owned());
        assert_eq!(
            write_event(&mut Vec::new(), &prose).expect_err("prose rejected"),
            OutputError::NotAnEvent
        );
    }

    #[test]
    fn writer_and_correlation_reject_objects_without_a_named_event() {
        let nameless = serde_json::json!({"schema": {"major": 3u64}, "event": 7u64});
        assert_eq!(
            write_event(&mut Vec::new(), &nameless).expect_err("event not a string"),
            OutputError::NotAnEvent
        );
        assert_eq!(
            with_correlation(nameless, "run-1").expect_err("event not a string"),
            OutputError::NotAnEvent
        );
    }

    #[test]
    fn writer_rejects_schemaless_object() {
        let fake = serde_json::json!({"event": "command_started"});
        assert_eq!(
            write_event(&mut Vec::new(), &fake).expect_err("no schema"),
            OutputError::NotAnEvent
        );
    }

    #[test]
    fn writer_rejects_unregistered_event() {
        let event = serde_json::json!({
            "schema": {"major": SCHEMA_MAJOR, "minor": SCHEMA_MINOR},
            "event": "not_registered"
        });
        assert_eq!(
            write_event(&mut Vec::new(), &event).expect_err("unregistered"),
            OutputError::UnregisteredEvent {
                event: "not_registered".to_owned()
            }
        );
    }

    #[test]
    fn writer_accepts_every_registered_event() {
        for name in EVENTS {
            let event = serde_json::json!({
                "schema": {"major": SCHEMA_MAJOR, "minor": SCHEMA_MINOR},
                "event": name
            });
            let mut buf = Vec::new();
            write_event(&mut buf, &event).expect(name);
            assert!(buf.ends_with(b"\n"));
        }
    }

    #[test]
    fn capability_event_shape() {
        let capability = CapabilityEvent {
            availability: "available".to_owned(),
            detail: "run lint analysis".to_owned(),
            effect: "apply".to_owned(),
            flags: vec!["--apply".to_owned()],
            name: "lint".to_owned(),
            outputs: vec!["text".to_owned(), "json".to_owned()],
            passthrough: true,
            reports: vec!["sarif".to_owned()],
            scope_policy: "default-//...".to_owned(),
            source: "cli-grammar".to_owned(),
        };
        let event = capability_event(&capability).expect("capability");
        assert_eq!(event["event"], Value::String("capability".to_owned()));
        assert_eq!(event["schema"], schema());
        assert_eq!(event["name"], Value::String("lint".to_owned()));
        assert_eq!(event["flags"][0], Value::String("--apply".to_owned()));
        assert_eq!(
            event,
            capability_value(&capability),
            "the checked entry point must agree with the value builder"
        );
        let mut buf = Vec::new();
        write_event(&mut buf, &event).expect("write");
        let parsed: Value = serde_json::from_slice(&buf).expect("parse");
        assert_eq!(
            parsed["availability"],
            Value::String("available".to_owned())
        );
        let mut with_unknown = event.clone();
        with_unknown["reader_future"] = Value::String("ignored".to_owned());
        assert_eq!(
            with_unknown["name"],
            Value::String("lint".to_owned()),
            "a new field must not move the fields a reader owns"
        );
        let mut bad = capability;
        bad.source = "probed".to_owned();
        let _error12 = capability_event(&bad).expect_err("expected an error");
        bad.source = "cli-grammar".to_owned();
        bad.availability = "maybe".to_owned();
        let _error13 = capability_event(&bad).expect_err("expected an error");
        bad.availability = "available".to_owned();
        bad.name = String::new();
        let _error14 = capability_event(&bad).expect_err("expected an error");
    }

    #[test]
    fn owned_file_event_shape() {
        let file = OwnedFileEvent {
            owns: "lines".to_owned(),
            path: ".gitignore".to_owned(),
            state: "current".to_owned(),
        };
        let event = owned_file_event(&file).expect("owned file");
        assert_eq!(event["event"], "owned_file");
        assert_eq!(event["path"], ".gitignore");
        assert_eq!(event["owns"], "lines");
        assert_eq!(event["state"], "current");
        let mut bad = file;
        bad.state.clear();
        let _error15 = owned_file_event(&bad).expect_err("expected an error");
    }

    #[test]
    fn slot_event_shape() {
        let event = slot_event(&SlotEvent {
            action: "list".to_owned(),
            base: Some("origin/main".to_owned()),
            branch: Some("topic".to_owned()),
            disk_bytes: Some(12),
            holder: None,
            path: "/pool/repo/1".to_owned(),
            reason: None,
            server: false,
            slot: Some(1),
            state: "free".to_owned(),
        })
        .expect("event");
        assert_eq!(event["event"], "slot");
        assert_eq!(event["slot"], 1u64);
        assert_eq!(event["branch"], "topic");
        assert_eq!(event["disk_bytes"], 12u64);
        assert_eq!(event["base"], "origin/main");
        assert!(event.get("holder").is_none());
        let unmeasured = slot_event(&SlotEvent {
            action: "list".to_owned(),
            base: None,
            branch: None,
            disk_bytes: None,
            holder: None,
            path: "/pool/repo/1".to_owned(),
            reason: None,
            server: false,
            slot: Some(1),
            state: "free".to_owned(),
        })
        .expect("event");
        assert!(unmeasured.get("disk_bytes").is_none());
        assert!(unmeasured.get("base").is_none());
        let bad = slot_event(&SlotEvent {
            action: "list".to_owned(),
            base: None,
            branch: None,
            disk_bytes: None,
            holder: None,
            path: String::new(),
            reason: None,
            server: false,
            slot: None,
            state: "free".to_owned(),
        });
        let _error16 = bad.expect_err("expected an error");
    }

    #[test]
    fn summary_event_shape() {
        let event = summary_event(&SummaryEvent {
            disk_bytes: Some(8192),
            disk_cache_bytes: Some(0x4000),
            servers: 3,
            servers_rss_bytes: 4096,
            slots: 2,
        });
        assert_eq!(event["event"], "summary");
        assert_eq!(event["servers"], 3u64);
        assert_eq!(event["servers_rss_bytes"], 4096u64);
        assert_eq!(event["disk_bytes"], 8192u64);
        assert_eq!(event["disk_cache_bytes"], 0x4000u64);
        let unmeasured = summary_event(&SummaryEvent {
            disk_bytes: None,
            disk_cache_bytes: None,
            servers: 0,
            servers_rss_bytes: 0,
            slots: 2,
        });
        assert!(unmeasured.get("disk_bytes").is_none());
        assert!(unmeasured.get("disk_cache_bytes").is_none());
        assert_eq!(unmeasured["slots"], 2u64);
    }

    #[test]
    fn init_plan_event_shape() {
        let mut finding = PlanFindingEvent {
            after: "rules_dx floor 0.75.0".to_owned(),
            before: "single_version_override 0.1.0".to_owned(),
            file: "MODULE.bazel".to_owned(),
            hint: "h".to_owned(),
            kind: "override_conflict".to_owned(),
            line: 3,
            strength: "advisory".to_owned(),
            subject: "rules_rust".to_owned(),
        };
        let event = init_plan_event(&finding).expect("event");
        assert_eq!(event["event"], "init_plan");
        assert_eq!(event["schema"], schema());
        assert_eq!(event["line"], 3u64);
        assert_eq!(event["strength"], "advisory");
        assert_eq!(event["path"], "MODULE.bazel");
        assert!(event.get("file").is_none());
        finding.line = 0;
        assert!(
            init_plan_event(&finding)
                .expect("event")
                .get("line")
                .is_none()
        );
        finding.strength = "bogus".to_owned();
        let _error17 = init_plan_event(&finding).expect_err("expected an error");
        finding.strength = "hard".to_owned();
        finding.file = String::new();
        let _error18 = init_plan_event(&finding).expect_err("expected an error");
    }

    #[test]
    fn status_event_shape() {
        let event = status_event(&StatusEvent {
            detail: "dx 0.0.0 vs module 0.0.0".to_owned(),
            hint: "dx status".to_owned(),
            name: "pin".to_owned(),
            severity: "info".to_owned(),
        })
        .expect("status");
        assert_eq!(event["event"], Value::String("status".to_owned()));
        assert_eq!(event["schema"], schema());
        assert_eq!(event["name"], Value::String("pin".to_owned()));
        assert_eq!(event["severity"], Value::String("info".to_owned()));
        let mut bad = StatusEvent {
            detail: "d".to_owned(),
            hint: "h".to_owned(),
            name: "pin".to_owned(),
            severity: "bogus".to_owned(),
        };
        let _error19 = status_event(&bad).expect_err("expected an error");
        bad.severity = String::new();
        let _error20 = status_event(&bad).expect_err("expected an error");
        assert!(
            status_event(&StatusEvent {
                detail: "d".to_owned(),
                hint: "h".to_owned(),
                name: String::new(),
                severity: "info".to_owned(),
            })
            .is_err()
        );
        let mut buf = Vec::new();
        write_event(&mut buf, &event).expect("write");
        assert!(buf.ends_with(b"\n"));
    }

    #[test]
    fn correlation_attaches_and_validates() {
        let operation =
            operation_event("run", "execute", Some(&["//app:bin".to_owned()])).expect("operation");
        assert!(operation.get("correlation").is_none());
        let correlated = with_correlation(operation, "run://app:bin").expect("correlation");
        assert_eq!(
            correlated["correlation"],
            Value::String("run://app:bin".to_owned())
        );
        assert_eq!(correlated["schema"], schema());
        let mut buf = Vec::new();
        write_event(&mut buf, &correlated).expect("write correlated");
        let parsed: Value = serde_json::from_slice(&buf).expect("parse");
        assert_eq!(
            parsed["correlation"],
            Value::String("run://app:bin".to_owned())
        );
        let update = operation_event("update", "execute", None).expect("op");
        let _error21 = with_correlation(update.clone(), "").expect_err("expected an error");
        let _error22 = with_correlation(update, "has space").expect_err("expected an error");
        let prose = Value::String("Running lint".to_owned());
        let _error23 = with_correlation(prose, "update:cargo").expect_err("expected an error");
    }

    #[test]
    fn schema_is_four_six_with_forward_compat() {
        assert_eq!(SCHEMA_MAJOR, 4);
        assert_eq!(SCHEMA_MINOR, 6);
        assert_eq!(schema(), serde_json::json!({"major": 4u64, "minor": 6u64}));
        assert!(!EVENTS.contains(&"test_case"));
        assert!(!EVENTS.contains(&"mutation"));
        let correlated = with_correlation(
            operation_event("run", "execute", None).expect("op"),
            "run://a:bin",
        )
        .expect("correlation");
        let reparsed: serde_json::Map<String, Value> =
            serde_json::from_value(correlated).expect("map");
        assert_eq!(
            reparsed.get("command"),
            Some(&Value::String("run".to_owned()))
        );
        assert_eq!(
            reparsed.get("correlation"),
            Some(&Value::String("run://a:bin".to_owned()))
        );
        let bare = operation_event("run", "execute", None).expect("bare");
        assert!(bare.get("correlation").is_none());
    }

    #[test]
    fn a_case_with_line_zero_leaves_the_line_out() {
        let outcome = TestOutcome {
            cases: vec![TestCase {
                line: Some(0),
                name: "t".to_owned(),
                outcome: "failed".to_owned(),
                ..TestCase::default()
            }],
            evidence_complete: true,
            outcome: "failed".to_owned(),
            target: "//a:t".to_owned(),
            ..TestOutcome::default()
        };
        let event = test_outcome_event(&outcome).expect("event");
        assert!(event["failing_cases"][0].get("line").is_none());
        let record = test_result_record(&outcome).expect("record");
        assert!(record["cases"][0].get("line").is_none());
    }

    #[test]
    fn readers_reject_other_schema_majors() {
        let line = serde_json::to_string(&command_started("lint", "check").expect("started"))
            .expect("line");
        assert_eq!(
            read_event(&line).expect("current")["event"],
            "command_started"
        );
        let newer = r#"{"schema":{"major":4,"minor":6},"event":"future","added":1}"#;
        assert_eq!(read_event(newer).expect("newer minor")["added"], 1u64);
        assert_eq!(
            read_event(r#"{"schema":{"major":1,"minor":1},"event":"command_started"}"#)
                .expect_err("old major"),
            OutputError::UnsupportedSchema { major: 1, minor: 1 }
        );
        assert_eq!(
            read_event(r#"{"schema":{"major":2,"minor":0},"event":"x"}"#).expect_err("old major"),
            OutputError::UnsupportedSchema { major: 2, minor: 0 }
        );
        assert_eq!(
            read_event(r#"{"schema":{"major":5,"minor":0},"event":"x"}"#).expect_err("new major"),
            OutputError::UnsupportedSchema { major: 5, minor: 0 }
        );
        for bad in [
            "",
            "Running lint",
            "[]",
            r#"{"event":"x"}"#,
            r#"{"schema":{"major":3},"event":"x"}"#,
            r#"{"schema":{"major":3,"minor":0}}"#,
        ] {
            assert_eq!(read_event(bad).expect_err(bad), OutputError::NotAnEvent);
        }
    }

    #[test]
    fn nested_phases_never_finish_the_parent() {
        let started = command_started("format", "check").expect("started");
        let started_nested =
            nest_phase_event(started, "check", "format", "check/format").expect("nest");
        assert_eq!(started_nested["event"], "phase_started");
        assert_eq!(started_nested["command"], "check");
        assert_eq!(started_nested["phase"], "format");
        assert_eq!(started_nested["mode"], "check");
        assert_eq!(started_nested["correlation"], "check/format");
        let finished = command_finished(
            1,
            &FinishedCounts {
                results_complete: Some(true),
                ..FinishedCounts::default()
            },
        );
        let finished_nested =
            nest_phase_event(finished, "check", "format", "check/format").expect("nest");
        assert_eq!(finished_nested["event"], "phase_finished");
        assert_eq!(finished_nested["exit_code"], 1i32);
        assert_eq!(finished_nested["results_complete"], true);
        let report = report_event("sarif", "out.sarif", true).expect("report");
        let report_nested = nest_phase_event(report, "check", "lint", "check/lint").expect("nest");
        assert_eq!(report_nested["event"], "report");
        assert!(report_nested.get("phase").is_none());
        assert_eq!(report_nested["correlation"], "check/lint");
        let twice = nest_phase_event(
            nest_phase_event(
                command_started("lint", "check").expect("started"),
                "check",
                "lint",
                "check/lint",
            )
            .expect("nest"),
            "check",
            "lint",
            "check/lint",
        );
        assert_eq!(twice.expect_err("nested twice"), OutputError::NotAnEvent);
        let _error24 = nest_phase_event(Value::Null, "check", "lint", "check/lint")
            .expect_err("expected an error");
        let _error25 = nest_phase_event(schema(), "check", "lint", "check/lint")
            .expect_err("expected an error");
        assert!(
            nest_phase_event(
                command_finished(0, &FinishedCounts::default()),
                "",
                "lint",
                "c"
            )
            .is_err()
        );
    }

    #[test]
    fn outcome_shape_omits_defaults() {
        let event = test_outcome_event(&TestOutcome {
            artifacts_collected: 1,
            attempt: Some(2),
            cached: Some(false),
            cases: vec![
                TestCase {
                    name: "ok".to_owned(),
                    outcome: "passed".to_owned(),
                    ..TestCase::default()
                },
                TestCase {
                    classname: Some("suite".to_owned()),
                    message: Some("boom".to_owned()),
                    name: "fails".to_owned(),
                    outcome: "failed".to_owned(),
                    ..TestCase::default()
                },
            ],
            cases_error: Some(0),
            cases_failed: Some(1),
            cases_skipped: Some(0),
            cases_total: Some(3),
            duration_millis: Some(29),
            evidence_complete: true,
            log_path: Some("/out/test.log".to_owned()),
            log_tail: Some("last\n".to_owned()),
            outcome: "failed".to_owned(),
            target: "//a:t".to_owned(),
            ..TestOutcome::default()
        })
        .expect("outcome");
        assert_eq!(event["event"], "test_outcome");
        assert_eq!(event["outcome"], "failed");
        assert_eq!(event["attempt"], 2u64);
        assert_eq!(event["cases_failed"], 1u64);
        assert_eq!(event["failing_cases"].as_array().expect("cases").len(), 1);
        assert_eq!(event["failing_cases"][0]["name"], "fails");
        assert_eq!(event["failing_cases"][0]["classname"], "suite");
        assert_eq!(event["failing_cases"][0]["message"], "boom");
        assert_eq!(event["log_path"], "/out/test.log");
        assert_eq!(event["log_tail"], "last\n");
        for field in [
            "configuration",
            "status",
            "cases_error",
            "cases_skipped",
            "artifacts",
            "evidence_complete",
            "cases_omitted",
            "cases",
            "final",
        ] {
            assert!(event.get(field).is_none(), "{field} is left out");
        }
        let replaced = TestOutcome {
            attempt: Some(1),
            evidence_complete: true,
            outcome: "failed".to_owned(),
            superseded: true,
            target: "//a:t".to_owned(),
            ..TestOutcome::default()
        };
        assert_eq!(
            test_outcome_event(&replaced).expect("event")["final"],
            false
        );
        assert_eq!(
            test_result_record(&replaced).expect("record")["final"],
            false
        );
        let incomplete = test_outcome_event(&TestOutcome {
            artifacts_missing: 1,
            cases_omitted: 3,
            outcome: "unknown".to_owned(),
            target: "//a:t".to_owned(),
            ..TestOutcome::default()
        })
        .expect("incomplete");
        assert_eq!(
            incomplete["artifacts"],
            serde_json::json!({"missing": 1u64})
        );
        assert_eq!(incomplete["evidence_complete"], false);
        assert_eq!(incomplete["cases_omitted"], 3u64);
        let _error26 = test_outcome_event(&TestOutcome::default()).expect_err("expected an error");
        assert!(
            test_outcome_event(&TestOutcome {
                target: "//a:t".to_owned(),
                ..TestOutcome::default()
            })
            .is_err()
        );
    }

    #[test]
    fn failing_cases_are_bounded_in_the_event_but_complete_in_the_record() {
        let cases: Vec<TestCase> = (0u32..12u32)
            .map(|n| TestCase {
                message: Some("x".repeat(EVENT_MESSAGE_LIMIT + 10)),
                name: format!("case{n}"),
                outcome: "failed".to_owned(),
                ..TestCase::default()
            })
            .collect();
        let outcome = TestOutcome {
            cases,
            evidence_complete: true,
            outcome: "failed".to_owned(),
            target: "//a:t".to_owned(),
            ..TestOutcome::default()
        };
        let event = test_outcome_event(&outcome).expect("event");
        assert_eq!(
            event["failing_cases"].as_array().expect("cases").len(),
            FAILING_CASE_LIMIT
        );
        assert_eq!(event["failing_cases_omitted"], 2u64);
        assert_eq!(
            event["failing_cases"][0]["message"]
                .as_str()
                .expect("message")
                .len(),
            EVENT_MESSAGE_LIMIT
        );
        let record = test_result_record(&outcome).expect("record");
        assert!(record.get("event").is_none());
        assert!(record.get("schema").is_none());
        assert_eq!(record["cases"].as_array().expect("cases").len(), 12);
        assert_eq!(
            record["cases"][0]["message"].as_str().expect("m").len(),
            EVENT_MESSAGE_LIMIT + 10
        );
    }

    #[test]
    fn cut_stops_on_a_char_boundary() {
        for wide in ["\u{e9}", "\u{20ac}", "\u{1f30d}"] {
            let message = format!("{}{wide}tail", "x".repeat(EVENT_MESSAGE_LIMIT - 1));
            let out = cut(&message, EVENT_MESSAGE_LIMIT);
            assert_eq!(out, "x".repeat(EVENT_MESSAGE_LIMIT - 1), "{wide}");
            assert!(out.len() <= EVENT_MESSAGE_LIMIT);
        }
        let exact = format!("{}\u{e9}tail", "x".repeat(EVENT_MESSAGE_LIMIT - 2));
        let out = cut(&exact, EVENT_MESSAGE_LIMIT);
        assert_eq!(out.len(), EVENT_MESSAGE_LIMIT);
        assert!(out.ends_with('\u{e9}'));
        assert_eq!(cut("", 5), "");
        assert_eq!(cut("abc", 0), "");
        assert_eq!(cut("\u{e9}", 1), "");
    }

    #[test]
    fn a_multibyte_case_message_straddling_the_limit_is_cut_whole() {
        let message = format!("{}\u{1f30d}tail", "x".repeat(EVENT_MESSAGE_LIMIT - 2));
        let outcome = TestOutcome {
            cases: vec![TestCase {
                message: Some(message.clone()),
                name: "wide".to_owned(),
                outcome: "failed".to_owned(),
                ..TestCase::default()
            }],
            evidence_complete: true,
            outcome: "failed".to_owned(),
            target: "//a:t".to_owned(),
            ..TestOutcome::default()
        };
        let event = test_outcome_event(&outcome).expect("event");
        let json = serde_json::to_string(&event).expect("json");
        let parsed: Value = serde_json::from_str(&json).expect("valid json");
        let cut_message = parsed["failing_cases"][0]["message"]
            .as_str()
            .expect("message");
        assert!(cut_message.len() <= EVENT_MESSAGE_LIMIT);
        assert!(message.starts_with(cut_message));
        assert!(!cut_message.contains('\u{1f30d}'));
        assert!(!cut_message.contains('\u{fffd}'));
        assert_eq!(cut_message, "x".repeat(EVENT_MESSAGE_LIMIT - 2));
        let record = test_result_record(&outcome).expect("record");
        assert_eq!(
            record["cases"][0]["message"].as_str(),
            Some(message.as_str())
        );
    }

    #[test]
    fn finished_counts_report_passed_and_cached_tests() {
        let counts = |tests| {
            command_finished(
                0,
                &FinishedCounts {
                    tests,
                    ..FinishedCounts::default()
                },
            )
        };
        assert_eq!(
            counts(Some(TestCounts {
                cached: 2,
                failed: 1,
                no_cases: 3,
                passed: 5,
                skipped: 4,
            }))["tests"],
            serde_json::json!({"passed": 5u64, "failed": 1u64, "cached": 2u64, "no_cases": 3u64, "skipped": 4u64})
        );
        assert_eq!(
            counts(Some(TestCounts::default()))["tests"],
            serde_json::json!({"passed": 0u64, "failed": 0u64, "cached": 0u64, "no_cases": 0u64, "skipped": 0u64})
        );
        assert!(counts(None).get("tests").is_none());
    }

    #[test]
    fn write_event_reports_broken_pipe() {
        struct BrokenPipe;
        impl Write for BrokenPipe {
            fn flush(&mut self) -> Result<()> {
                Ok(())
            }
            fn write(&mut self, _buf: &[u8]) -> Result<usize> {
                Err(Error::new(ErrorKind::BrokenPipe, "broken pipe"))
            }
        }
        let event = command_started("status", "default").expect("started");
        Write::flush(&mut BrokenPipe).expect("flush");
        let error = write_event(&mut BrokenPipe, &event).expect_err("broken pipe");
        assert!(error.is_broken_pipe());
    }
}

#[cfg(test)]
mod build_failure_tests {
    use super::*;

    fn sample() -> BuildFailureEvent {
        BuildFailureEvent {
            category: "compile_failed".to_owned(),
            configuration: None,
            count: 1,
            diagnostics: vec![FailureDiagnostic {
                code: Some("E0425".to_owned()),
                column: None,
                line: Some(3),
                message: "cannot find value".to_owned(),
                path: Some("a/lib.rs".to_owned()),
                related: Vec::new(),
                severity: "error".to_owned(),
            }],
            diagnostics_status: "parsed".to_owned(),
            diagnostics_total: 1,
            exit_code: Some(1),
            message: None,
            mnemonic: Some("Rustc".to_owned()),
            primary_output: None,
            stage: "compilation".to_owned(),
            target: Some("//a:lib".to_owned()),
            target_kind: "other".to_owned(),
            targets: Vec::new(),
            tool: Some("rustc".to_owned()),
        }
    }

    #[test]
    fn missing_facts_are_left_out() {
        let event = build_failure_event(&sample()).expect("event");
        assert_eq!(event["event"], "build_failure");
        assert_eq!(event["record_version"], 1u64);
        assert_eq!(event["configuration"], "unknown");
        assert_eq!(event["action"]["primary_output"], "unknown");
        assert!(event.get("count").is_none());
        assert_eq!(event["action"]["exit_code"], 1i32);
        assert_eq!(event["diagnostics"]["items"][0]["code"], "E0425");
        assert!(event["diagnostics"]["items"][0].get("column").is_none());
    }

    fn related(role: &str, message: &str) -> FailureRelated {
        FailureRelated {
            applicability: None,
            column: None,
            line: None,
            message: message.to_owned(),
            path: None,
            replacement: None,
            role: role.to_owned(),
        }
    }

    #[test]
    fn related_items_keep_their_order() {
        let mut failure = sample();
        let mut help = related("help", "use `x`");
        help.path = Some("a/lib.rs".to_owned());
        help.line = Some(3);
        help.replacement = Some("x".to_owned());
        help.applicability = Some("MaybeIncorrect".to_owned());
        failure.diagnostics[0].related = vec![related("label", "first"), help];
        let event = build_failure_event(&failure).expect("event");
        let items = &event["diagnostics"]["items"][0]["related"];
        assert_eq!(items[0]["role"], "label");
        assert_eq!(items[0]["message"], "first");
        assert!(items[0].get("path").is_none());
        assert_eq!(items[1]["role"], "help");
        assert_eq!(items[1]["path"], "a/lib.rs");
        assert_eq!(items[1]["line"], 3u64);
        assert!(items[1].get("column").is_none());
        assert_eq!(items[1]["replacement"], "x");
        assert_eq!(items[1]["applicability"], "MaybeIncorrect");
    }

    #[test]
    fn empty_related_is_left_out_and_empty_role_is_refused() {
        let mut failure = sample();
        let event = build_failure_event(&failure).expect("event");
        assert!(event["diagnostics"]["items"][0].get("related").is_none());
        failure.diagnostics[0].related = vec![related("", "text")];
        let _error27 = build_failure_event(&failure).expect_err("expected an error");
    }

    #[test]
    fn repeated_failures_carry_a_count_and_their_targets() {
        let mut failure = sample();
        failure.count = 3;
        failure.targets = vec!["//b:lib".to_owned(), "//c:lib".to_owned()];
        let event = build_failure_event(&failure).expect("event");
        assert_eq!(event["count"], 3u64);
        assert_eq!(event["targets"], serde_json::json!(["//b:lib", "//c:lib"]));
        failure.mnemonic = None;
        failure.exit_code = None;
        failure.diagnostics_status = "unknown".to_owned();
        let bare = build_failure_event(&failure).expect("bare");
        assert_eq!(bare["action"]["mnemonic"], "unknown");
        assert_eq!(bare["diagnostics"]["status"], "unknown");
    }

    #[test]
    fn an_empty_stage_is_rejected() {
        let mut failure = sample();
        failure.stage.clear();
        let _error28 = build_failure_event(&failure).expect_err("expected an error");
    }

    fn coverage_fixture() -> CoverageEvent {
        CoverageEvent {
            cell: "linux_x86_64".to_owned(),
            collector: None,
            covered_lines: 7,
            dirty: false,
            dx_version: "1.2.3".to_owned(),
            eligible_files: 3,
            eligible_lines: 8,
            errors: 2,
            excluded_files: 1,
            excluded_lines: 2,
            minimum: Some(100),
            passed: false,
            raw_lines: 10,
            sha: None,
            support_files: 4,
            unsupported_files: 5,
        }
    }

    #[test]
    fn coverage_event_names_candidate_and_collector_when_known() {
        let mut coverage = coverage_fixture();
        coverage.sha = Some("abc".to_owned());
        coverage.dirty = true;
        coverage.collector = Some("bazel 9.0.0".to_owned());
        let event = coverage_event(&coverage).expect("coverage");
        assert_eq!(event["sha"], "abc");
        assert_eq!(event["dirty"], true);
        assert_eq!(event["collector"], "bazel 9.0.0");
        let bare = coverage_event(&coverage_fixture()).expect("coverage");
        for key in ["sha", "dirty", "collector"] {
            assert!(bare.get(key).is_none(), "{key}: {bare}");
        }
    }

    #[test]
    fn coverage_event_carries_every_count() {
        let event = coverage_event(&coverage_fixture()).expect("coverage");
        assert_eq!(
            event,
            serde_json::json!({
                "schema": schema(),
                "event": "coverage",
                "cell": "linux_x86_64",
                "covered_lines": 7u64,
                "eligible_lines": 8u64,
                "raw_lines": 10u64,
                "excluded_lines": 2u64,
                "eligible_files": 3u64,
                "support_files": 4u64,
                "excluded_files": 1u64,
                "unsupported_files": 5u64,
                "minimum": 100u64,
                "result": "fail",
                "errors": 2u64,
                "dx_version": "1.2.3",
            })
        );
    }

    fn changed_fixture() -> ChangedLineCoverageEvent {
        ChangedLineCoverageEvent {
            base: "origin/main".to_owned(),
            covered_lines: 3,
            dx_version: "1.2.3".to_owned(),
            eligible_lines: 4,
            merge_base: "abc123".to_owned(),
            minimum: 80,
            result: "incomplete".to_owned(),
            uncovered: vec![("src/a.rs".to_owned(), 7)],
            uninstrumented: vec!["src/b.rs".to_owned()],
        }
    }

    #[test]
    fn changed_line_coverage_event_carries_the_gate() {
        let event = changed_line_coverage_event(&changed_fixture()).expect("event");
        assert_eq!(
            event,
            serde_json::json!({
                "schema": schema(),
                "event": "changed_line_coverage",
                "base": "origin/main",
                "merge_base": "abc123",
                "minimum": 80u64,
                "covered_lines": 3u64,
                "eligible_lines": 4u64,
                "uncovered": [{"path": "src/a.rs", "line": 7i32}],
                "uninstrumented": ["src/b.rs"],
                "result": "incomplete",
                "dx_version": "1.2.3",
            })
        );
        assert!(EVENTS.contains(&"changed_line_coverage"));
    }

    #[test]
    fn changed_line_coverage_event_rejects_bad_fields() {
        let mut no_version = changed_fixture();
        no_version.dx_version.clear();
        let _error29 = changed_line_coverage_event(&no_version).expect_err("expected an error");
        let mut bad_result = changed_fixture();
        bad_result.result = "maybe".to_owned();
        let _error30 = changed_line_coverage_event(&bad_result).expect_err("expected an error");
        let mut bad_minimum = changed_fixture();
        bad_minimum.minimum = 101;
        let _error31 = changed_line_coverage_event(&bad_minimum).expect_err("expected an error");
        let mut bad_covered = changed_fixture();
        bad_covered.covered_lines = 5;
        let _error32 = changed_line_coverage_event(&bad_covered).expect_err("expected an error");
        let mut empty_path = changed_fixture();
        empty_path.uncovered = vec![(String::new(), 1)];
        let _error33 = changed_line_coverage_event(&empty_path).expect_err("expected an error");
        let mut empty_uninstrumented = changed_fixture();
        empty_uninstrumented.uninstrumented = vec![String::new()];
        let _error34 =
            changed_line_coverage_event(&empty_uninstrumented).expect_err("expected an error");
        let mut unavailable = changed_fixture();
        unavailable.result = "unavailable".to_owned();
        unavailable.base.clear();
        unavailable.merge_base.clear();
        let _value35 = changed_line_coverage_event(&unavailable).expect("expected success");
    }

    #[test]
    fn coverage_event_omits_an_absent_minimum_and_rejects_empty_names() {
        let mut coverage = coverage_fixture();
        coverage.minimum = None;
        let event = coverage_event(&coverage).expect("coverage");
        assert!(event.get("minimum").is_none(), "{event}");
        coverage.cell.clear();
        let _error36 = coverage_event(&coverage).expect_err("expected an error");
        let mut blank_version = coverage_fixture();
        blank_version.dx_version.clear();
        let _error37 = coverage_event(&blank_version).expect_err("expected an error");
    }
}
