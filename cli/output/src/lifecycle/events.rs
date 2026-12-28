use super::types::{
    BenchmarkEvent, BenchmarkResult, CapabilityEvent, ChangedLineCoverageEvent, ConfigFileEvent,
    CoverageEvent, FamilyToolsEvent, FindingsAcceptedEvent, OwnedFileEvent, PlanFindingEvent,
    SlotEvent, StatusEvent, SummaryEvent,
};
use super::{EVENTS, SCHEMA_MAJOR, SCHEMA_MINOR};
use crate::severity::Severity;
use crate::validation::{OutputError, check_correlation, parse_digest};
use serde_json::{Value, json};

const CHANGED_LINE_RESULTS: &[&str] = &[
    "pass",
    "fail",
    "not-applicable",
    "incomplete",
    "unavailable",
];

#[must_use]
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
    if !map.get("schema").is_some_and(Value::is_object) {
        return Err(OutputError::NotAnEvent);
    }
    Ok(value)
}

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

#[inline]
pub fn benchmark_event(event: &BenchmarkEvent) -> Result<Value, OutputError> {
    nonempty("target", &event.target)?;
    let mut map = base("benchmark");
    let _unused13 = map.insert("target".to_owned(), Value::String(event.target.clone()));
    let _unused14 = map.insert(
        "results".to_owned(),
        event.results.iter().map(benchmark_result).collect(),
    );
    Ok(Value::Object(map))
}

fn benchmark_result(result: &BenchmarkResult) -> Value {
    let mut value = json!({
        "name": result.name,
        "unit": result.unit,
        "mean": result.mean,
        "stddev": result.stddev,
        "iterations": result.iterations,
    });
    for (name, field) in [
        ("baseline", result.baseline),
        ("delta_pct", result.delta_pct),
    ] {
        if let (Some(fields), Some(number)) = (value.as_object_mut(), field) {
            let _unused15 = fields.insert(name.to_owned(), Value::from(number));
        }
    }
    value
}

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

#[inline]
pub fn findings_accepted_event(entry: &FindingsAcceptedEvent) -> Result<Value, OutputError> {
    nonempty("tool", &entry.tool)?;
    let left = entry.left.iter().map(|left| {
        nonempty("reason", &left.reason)?;
        Ok::<Value, OutputError>(json!({"reason": left.reason, "count": left.count}))
    });
    let mut map = base("findings_accepted");
    map.extend([
        ("tool".to_owned(), json!(entry.tool)),
        ("accepted".to_owned(), json!(entry.accepted)),
        ("left".to_owned(), left.collect::<Result<_, _>>()?),
    ]);
    Ok(Value::Object(map))
}

#[inline]
pub fn config_file_event(file: &ConfigFileEvent) -> Result<Value, OutputError> {
    nonempty("tool", &file.tool)?;
    nonempty("path", &file.file)?;
    nonempty("role", &file.role)?;
    let mut map = base("config_file");
    let _unused33 = map.insert("tool".to_owned(), Value::String(file.tool.clone()));
    let _unused34 = map.insert("path".to_owned(), Value::String(file.file.clone()));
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

#[inline]
pub fn init_plan_event(finding: &PlanFindingEvent) -> Result<Value, OutputError> {
    nonempty("kind", &finding.kind)?;
    nonempty("subject", &finding.subject)?;
    nonempty("before", &finding.before)?;
    nonempty("after", &finding.after)?;
    nonempty("file", &finding.file)?;
    nonempty("hint", &finding.hint)?;
    let mut map = base("init_plan");
    for (key, value) in [
        ("kind", &finding.kind),
        ("subject", &finding.subject),
        ("before", &finding.before),
        ("after", &finding.after),
        ("path", &finding.file),
        ("hint", &finding.hint),
    ] {
        let _unused39 = map.insert(key.to_owned(), Value::String(value.clone()));
    }
    if finding.line > 0 {
        let _unused40 = map.insert("line".to_owned(), Value::from(finding.line as u64));
    }
    Ok(Value::Object(map))
}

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
        "status".to_owned(),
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

#[inline]
pub fn changed_line_coverage_event(gate: &ChangedLineCoverageEvent) -> Result<Value, OutputError> {
    nonempty("dx_version", &gate.dx_version)?;
    if !CHANGED_LINE_RESULTS.contains(&gate.result.as_str()) {
        return Err(OutputError::BadValue {
            field: "changed_line_coverage status",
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
    let _unused67 = map.insert("status".to_owned(), Value::String(gate.result.clone()));
    let _unused68 = map.insert(
        "dx_version".to_owned(),
        Value::String(gate.dx_version.clone()),
    );
    Ok(Value::Object(map))
}

#[must_use]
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
    let per_server = summary
        .server_rss
        .iter()
        .map(|server| {
            let mut entry = serde_json::Map::new();
            let _pid = entry.insert("pid".to_owned(), Value::from(server.pid));
            let _rss = entry.insert("rss_bytes".to_owned(), Value::from(server.rss_bytes));
            if let Some(workspace) = server.workspace.as_deref() {
                let _workspace = entry.insert("workspace".to_owned(), Value::from(workspace));
            }
            Value::Object(entry)
        })
        .collect();
    let _per_server = map.insert("server_rss".to_owned(), Value::Array(per_server));
    for (key, bytes) in [
        ("memory_total_bytes", summary.memory_total_bytes),
        ("memory_available_bytes", summary.memory_available_bytes),
        ("cache_free_bytes", summary.cache_free_bytes),
    ] {
        if let Some(bytes) = bytes {
            let _capacity = map.insert(key.to_owned(), Value::from(bytes));
        }
    }
    Value::Object(map)
}

#[must_use]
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
