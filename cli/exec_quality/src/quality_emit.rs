use alloc::collections::BTreeMap;
use std::io::Write;

use dx_output::{
    ChangeEffect, ChangeKind, DiagnosticEvent, FindingRecord, NoticeEvent, OutputMode, Position,
    Resolution, Snapshot, Span, change_value, finding_value, notice_event, refusal_value,
};

use crate::quality_reconcile::Conflict;
use crate::quality_reports::Snapshots;
use dx_exec_core::common::{
    FileChange, REASON_INCOMPLETE_COLLECTION, change_event_for, check_stdout_write, emit_built,
    emit_event, text_finding,
};
use dx_plan::args::QualityRequest;
use dx_plan::reports::sarif::byte_to_line;

const DEFAULT_MAX_FINDINGS: u32 = 50;

pub(crate) struct EmitInputs<'input> {
    pub applied: &'input BTreeMap<String, bool>,
    pub changes: &'input [FileChange],
    pub conflicts: &'input [Conflict],
    pub not_applied: &'input [(String, &'static str)],
    pub original_digests: &'input BTreeMap<String, [u8; 32]>,
    pub patch: &'input str,
    pub request: &'input QualityRequest,
    pub snapshots: &'input Snapshots,
    pub status: &'input [DiagnosticEvent],
    pub stdout_report: bool,
    pub terminal_digests: &'input BTreeMap<String, [u8; 32]>,
}

#[derive(Default)]
pub(crate) struct EmitCounts {
    pub applied_count: u64,
    pub findings_omitted: u64,
    pub not_applied_count: u64,
}

fn cap_per_tool(
    records: Vec<FindingRecord>,
    limit: u32,
) -> (Vec<FindingRecord>, BTreeMap<String, u64>) {
    let mut seen: BTreeMap<String, u64> = BTreeMap::new();
    let mut omitted: BTreeMap<String, u64> = BTreeMap::new();
    let mut kept = Vec::new();
    for record in records {
        let count = seen.entry(record.diagnostic.tool.clone()).or_insert(0);
        *count += 1;
        if limit == 0 || *count <= u64::from(limit) {
            kept.push(record);
        } else {
            *omitted.entry(record.diagnostic.tool.clone()).or_insert(0) += 1;
        }
    }
    (kept, omitted)
}

fn span_of(
    snapshots: &Snapshots,
    snapshot: Snapshot,
    file_path: Option<&String>,
    range: Option<(u64, u64)>,
) -> Option<Span> {
    let path = file_path?;
    let (start, end) = range?;
    let text = snapshots.get(&(snapshot, path.clone()))?;
    let (start_line, start_column) = byte_to_line(path, text, start).ok()?;
    let (end_line, end_column) = byte_to_line(path, text, end).ok()?;
    Some((
        Position {
            line: start_line,
            column: start_column,
        },
        Position {
            line: end_line,
            column: end_column,
        },
    ))
}

fn same_place(first: &DiagnosticEvent, second: &DiagnosticEvent) -> bool {
    first.snapshot == second.snapshot && first.path == second.path && first.range == second.range
}

pub(crate) fn equivalent(first: &DiagnosticEvent, second: &DiagnosticEvent) -> bool {
    same_place(first, second)
        && first.severity == second.severity
        && first.tool == second.tool
        && first.rule == second.rule
        && first.message == second.message
        && first.fixable == second.fixable
        && first.resolution == second.resolution
        && first.related == second.related
        && first.package == second.package
}

pub(crate) fn finding_records(
    status: &[DiagnosticEvent],
    snapshots: &Snapshots,
    original_digests: &BTreeMap<String, [u8; 32]>,
    terminal_digests: &BTreeMap<String, [u8; 32]>,
) -> Vec<FindingRecord> {
    let mut records: Vec<FindingRecord> = Vec::new();
    for diagnostic in status {
        let proven = diagnostic
            .path
            .as_ref()
            .is_some_and(|path| match diagnostic.snapshot {
                Snapshot::Initial => original_digests.contains_key(path),
                Snapshot::Terminal => terminal_digests.contains_key(path),
            });
        if proven {
            let folded = records
                .iter_mut()
                .rev()
                .take_while(|record| same_place(&record.diagnostic, diagnostic))
                .find(|record| equivalent(&record.diagnostic, diagnostic));
            if let Some(record) = folded {
                record.count += 1;
                for origin in &diagnostic.origins {
                    if !record.diagnostic.origins.contains(origin) {
                        record.diagnostic.origins.push(origin.clone());
                    }
                }
                record.diagnostic.origins.sort();
                continue;
            }
        }
        let mut record = FindingRecord::single(diagnostic.clone());
        record.span = span_of(
            snapshots,
            diagnostic.snapshot,
            diagnostic.path.as_ref(),
            diagnostic.range,
        );
        record.related_spans = diagnostic
            .related
            .iter()
            .map(|item| {
                span_of(
                    snapshots,
                    diagnostic.snapshot,
                    item.path.as_ref(),
                    item.range,
                )
            })
            .collect();
        records.push(record);
    }
    records
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the value is built for this one call"
)]
pub(crate) fn emit_findings(
    inputs: EmitInputs<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<EmitCounts, i32> {
    let EmitInputs {
        request,
        conflicts,
        not_applied,
        patch,
        applied: _applied,
        changes: _changes,
        original_digests: _original_digests,
        snapshots: _snapshots,
        status: _status,
        stdout_report: _stdout_report,
        terminal_digests: _terminal_digests,
    } = inputs;
    let counts = if request.common.output == OutputMode::Json {
        emit_json_findings(&inputs, out)?
    } else if matches!(request.common.output, OutputMode::Text { quiet: _quiet }) {
        emit_text_findings(&inputs, out, err)?
    } else {
        for (path, reason) in not_applied {
            dx_output::write_stderr(err, format_args!("Not applied: {path} ({reason})\n"));
        }
        check_stdout_write(out.write_all(patch.as_bytes()))?;
        EmitCounts::default()
    };
    for conflict in conflicts {
        dx_output::write_stderr(
            err,
            format_args!(
                "Conflict: {} ({}; producers: {})\n",
                conflict.path,
                conflict.reason,
                conflict.producers.join(", ")
            ),
        );
    }
    if !conflicts.is_empty() {
        dx_output::write_stderr(
            err,
            format_args!(
                "next: resolve the Conflict files listed above by hand or fix one producer, then run the command again.\n"
            ),
        );
    }
    Ok(counts)
}

fn emit_json_findings(inputs: &EmitInputs<'_>, out: &mut dyn Write) -> Result<EmitCounts, i32> {
    let EmitInputs {
        request,
        status,
        changes,
        applied,
        not_applied,
        conflicts,
        snapshots,
        original_digests,
        terminal_digests,
        patch: _patch,
        stdout_report: _stdout_report,
    } = *inputs;
    let mut applied_count = 0u64;
    let mut not_applied_count = 0u64;
    let mutating = request.applies();
    let resolved: Vec<DiagnosticEvent> = status
        .iter()
        .map(|diagnostic| {
            let mut event_diagnostic = diagnostic.clone();
            if mutating && event_diagnostic.snapshot == Snapshot::Initial {
                let is_applied = event_diagnostic
                    .path
                    .as_ref()
                    .is_some_and(|path| applied.get(path).copied().unwrap_or(false));
                event_diagnostic.resolution = Some(if is_applied {
                    Resolution::Remaining
                } else {
                    Resolution::NotApplied
                });
            }
            event_diagnostic
        })
        .collect();
    let records = finding_records(&resolved, snapshots, original_digests, terminal_digests);
    let limit = request.common.max_findings.unwrap_or(DEFAULT_MAX_FINDINGS);
    let (records, omitted) = cap_per_tool(records, limit);
    for record in &records {
        emit_event(out, &finding_value(record))?;
    }
    let findings_omitted: u64 = omitted.values().sum();
    if findings_omitted > 0 {
        let tools: Vec<String> = omitted
            .iter()
            .map(|(tool, count)| format!("{tool}: {count}"))
            .collect();
        let notice = NoticeEvent {
            related_command: Some(request.command.name().to_owned()),
            ..NoticeEvent::info(
                "findings_truncated",
                format!(
                    "{findings_omitted} finding(s) left out ({}); the command_finished counts are exact. Raise --max-findings or write a SARIF report with --report sarif=<dest> to see them.",
                    tools.join(", ")
                ),
            )
        };
        emit_built(out, notice_event(&notice))?;
    }
    let include_edits = request.common.include_edits;
    for change in changes {
        let (effect, reason) = if !mutating {
            (ChangeEffect::Proposed, None)
        } else if applied.get(&change.path).copied().unwrap_or(false) {
            applied_count += 1;
            (ChangeEffect::Applied, None)
        } else {
            not_applied_count += 1;
            (
                ChangeEffect::Refused,
                Some(
                    not_applied
                        .iter()
                        .find(|(path, _)| path == &change.path)
                        .map_or(REASON_INCOMPLETE_COLLECTION, |(_, reason)| *reason),
                ),
            )
        };
        emit_event(
            out,
            &change_value(&change_event_for(change), effect, reason, include_edits),
        )?;
    }
    for conflict in conflicts {
        if mutating {
            not_applied_count += 1;
        }
        emit_event(
            out,
            &refusal_value(&conflict.path, ChangeKind::Modify, conflict.reason),
        )?;
    }
    Ok(EmitCounts {
        applied_count,
        findings_omitted,
        not_applied_count,
    })
}

fn emit_text_findings(
    inputs: &EmitInputs<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<EmitCounts, i32> {
    let EmitInputs {
        request,
        status,
        applied,
        not_applied,
        stdout_report,
        snapshots,
        original_digests,
        terminal_digests,
        changes: _changes,
        conflicts: _conflicts,
        patch: _patch,
    } = *inputs;
    let mut applied_count = 0u64;
    let mut not_applied_count = 0u64;
    let human: &mut dyn Write = if stdout_report { err } else { out };
    let required = !stdout_report;
    for record in finding_records(status, snapshots, original_digests, terminal_digests) {
        let line = text_finding(&record);
        human_line(human, required, &line)?;
    }
    if request.applies() {
        for (path, _) in applied.iter().filter(|(_, written)| **written) {
            human_line(human, required, &format!("Applied: {path}"))?;
        }
        applied_count = applied.values().filter(|applied| **applied).count() as u64;
        not_applied_count = not_applied.len() as u64;
        if applied_count > 0 {
            human_line(
                human,
                required,
                &format!("Applied {applied_count} file(s)."),
            )?;
        }
        if request.unsafe_fixes && request.chatty() {
            human_line(
                human,
                required,
                "--unsafe: fixes the tools mark unsafe were included; review them.",
            )?;
        }
    }
    for (path, reason) in not_applied {
        dx_output::write_stderr(err, format_args!("Not applied: {path} ({reason})\n"));
    }
    Ok(EmitCounts {
        applied_count,
        not_applied_count,
        findings_omitted: 0,
    })
}

fn human_line(human: &mut dyn Write, required: bool, line: &str) -> Result<(), i32> {
    let result = writeln!(human, "{line}");
    if required {
        check_stdout_write(result)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_output::Severity;

    fn record(tool: &str, n: u64) -> FindingRecord {
        FindingRecord {
            diagnostic: DiagnosticEvent::new(Severity::Warning, tool, format!("finding {n}")),
            span: None,
            related_spans: Vec::new(),
            count: 1,
        }
    }

    #[test]
    fn the_cap_applies_to_each_tool_and_counts_what_it_drops() {
        let mut records: Vec<FindingRecord> = (0..120).map(|n| record("ruff", n)).collect();
        records.extend((0..3).map(|n| record("clippy", n)));
        let (kept, omitted) = cap_per_tool(records, 50);
        assert_eq!(kept.len(), 53);
        assert_eq!(omitted.get("ruff"), Some(&70));
        assert!(!omitted.contains_key("clippy"));
    }

    #[test]
    fn zero_keeps_every_finding() {
        let records: Vec<FindingRecord> = (0..120).map(|n| record("ruff", n)).collect();
        let (kept, omitted) = cap_per_tool(records, 0);
        assert_eq!(kept.len(), 120);
        assert!(omitted.is_empty());
    }
}
