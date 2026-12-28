use super::events::{base, nonempty};
use super::types::{
    BuildFailureEvent, FailureFacts, FailureRelated, GenerationDetail, TestCase, TestOutcome,
};
use super::{BUILD_FAILURE_RECORD_VERSION, EVENT_MESSAGE_LIMIT, FAILING_CASE_LIMIT};
use crate::findings::fix_value;
use crate::validation::{OutputError, check_path};
use dx_error::Location;
use dx_error::code::ErrorCode;
use serde_json::{Value, json};

#[inline]
pub fn error_event(
    code: ErrorCode,
    message: &str,
    path: Option<&str>,
    flag: Option<&str>,
    phase: Option<&str>,
) -> Result<Value, OutputError> {
    let mut map = error_map(code, message, path, flag, phase)?;
    known_facts(&mut map, code);
    Ok(Value::Object(map))
}

fn known_facts(map: &mut serde_json::Map<String, Value>, code: ErrorCode) {
    let _cause = map.insert("cause".to_owned(), Value::from(code.cause().name()));
    let _next = map.insert("next".to_owned(), Value::from(code.step()));
}

#[inline]
pub fn generation_error_event(
    code: ErrorCode,
    message: &str,
    path: Option<&str>,
    phase: Option<&str>,
    detail: &GenerationDetail<'_>,
) -> Result<Value, OutputError> {
    let mut map = error_map(code, message, path, None, phase)?;
    known_facts(&mut map, code);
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
        let _unused87 = map.insert("fix".to_owned(), fix_value(file, directive));
    }
    Ok(Value::Object(map))
}

fn error_map(
    code: ErrorCode,
    message: &str,
    path: Option<&str>,
    flag: Option<&str>,
    phase: Option<&str>,
) -> Result<serde_json::Map<String, Value>, OutputError> {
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
    let _unused88 = map.insert("code".to_owned(), Value::from(code.name()));
    let _explanation = map.insert("explanation".to_owned(), Value::from(code.explanation()));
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

#[inline]
pub fn failure_event(
    code: ErrorCode,
    message: &str,
    phase: Option<&str>,
    facts: &FailureFacts<'_>,
) -> Result<Value, OutputError> {
    nonempty("cause", facts.cause)?;
    let mut map = error_map(code, message, None, None, phase)?;
    let _unused93 = map.insert("cause".to_owned(), Value::String(facts.cause.to_owned()));
    if let Some(status) = facts.status {
        let _unused94 = map.insert("exit_code".to_owned(), Value::from(status));
    }
    if let Some(excerpt) = facts.excerpt {
        let _unused95 = map.insert("excerpt".to_owned(), Value::String(excerpt.text.clone()));
        let _unused96 = map.insert("truncated".to_owned(), Value::Bool(excerpt.truncated));
    }
    if let Some(location) = facts.location {
        let _file = map.insert("path".to_owned(), Value::String(location.file().to_owned()));
        if let Some(line) = location.line() {
            let _line = map.insert("line".to_owned(), Value::from(line));
        }
    }
    if let Some(next) = facts.next {
        nonempty("next", next)?;
        let _unused97 = map.insert("next".to_owned(), Value::String(next.to_owned()));
    }
    Ok(Value::Object(map))
}

#[inline]
pub fn located_event(
    code: ErrorCode,
    message: &str,
    location: Option<&Location>,
) -> Result<Value, OutputError> {
    failure_event(
        code,
        message,
        Some("execute"),
        &FailureFacts {
            cause: code.cause().name(),
            excerpt: None,
            location,
            next: Some(code.step()),
            status: None,
        },
    )
}

pub(crate) fn opt_str(
    map: &mut serde_json::Map<String, Value>,
    field: &str,
    value: Option<&String>,
) {
    if let Some(text) = value {
        let _unused98 = map.insert(field.to_owned(), Value::String(text.clone()));
    }
}

fn opt_u64(map: &mut serde_json::Map<String, Value>, field: &str, value: Option<u64>) {
    if let Some(number) = value {
        let _unused99 = map.insert(field.to_owned(), Value::from(number));
    }
}

pub(super) fn cut(text: &str, limit: usize) -> &str {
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
    let _unused101 = map.insert("status".to_owned(), Value::String(case.outcome.clone()));
    opt_str(&mut map, "path", case.file.as_ref());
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
    nonempty("status", &outcome.outcome)?;
    let _unused103 = map.insert("target".to_owned(), Value::String(outcome.target.clone()));
    opt_str(map, "configuration", outcome.configuration.as_ref());
    let _unused104 = map.insert("status".to_owned(), Value::String(outcome.outcome.clone()));
    opt_str(map, "bazel_status", outcome.bazel_status.as_ref());
    if let Some(cached) = outcome.cached {
        let _unused105 = map.insert("cached".to_owned(), Value::Bool(cached));
    }
    opt_u64(map, "run", outcome.run.map(u64::from));
    opt_u64(map, "shard", outcome.shard.map(u64::from));
    opt_u64(map, "attempt", outcome.attempt.map(u64::from));
    if outcome.superseded {
        let _unused106 = map.insert("final".to_owned(), Value::Bool(false));
    }
    opt_u64(map, "duration_ms", outcome.duration_millis);
    opt_str(map, "size", outcome.size.as_ref());
    opt_u64(map, "timeout_seconds", outcome.timeout_seconds);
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
