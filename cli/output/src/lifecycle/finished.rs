use super::EVENTS;
use super::events::base;
use super::types::{ActionCounts, FinishedCounts};
use crate::validation::OutputError;
use serde_json::{Value, json};
use std::io::Error;
use std::io::Write;

#[must_use]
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
                let mut entry = json!({"phase": phase.phase, "duration_ms": phase.wall_ms});
                if let (Some(fields), Some(processes)) = (
                    entry.as_object_mut(),
                    phase.actions.as_ref().and_then(processes_json),
                ) {
                    let _unused151 = fields.insert("processes".to_owned(), processes);
                }
                if let Some(fields) = entry.as_object_mut() {
                    if let Some(configured) = phase.configured_targets {
                        let _unused155 =
                            fields.insert("configured_targets".to_owned(), Value::from(configured));
                    }
                    if let Some(critical) = phase.critical_path_ms {
                        let _unused153 =
                            fields.insert("critical_path_ms".to_owned(), Value::from(critical));
                    }
                    if !phase.mnemonics.is_empty() {
                        let mnemonics: Vec<Value> = phase
                            .mnemonics
                            .iter()
                            .map(|row| json!({"mnemonic": row.mnemonic, "cpu_ms": row.cpu_ms, "executed": row.executed}))
                            .collect();
                        let _unused154 =
                            fields.insert("mnemonics".to_owned(), Value::Array(mnemonics));
                    }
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
