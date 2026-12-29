use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;

use dx_digest::blake3 as digest;
use dx_output::{DiagnosticEvent, OutputMode, Snapshot, report_event};

use crate::results::Collected;
use dx_exec_core::common::{
    SourceRead, apply_to_bytes, check_stdout_write, emit_built, report_failed, report_write_failed,
    write_report_document,
};
use dx_exec_core::guidance::sarif_render_next;
use dx_plan::reports::{PlannedReport, ReportError, render_sarif_with_failures};

pub(crate) struct StandardReports<'input> {
    pub collected: &'input Collected,
    pub output: &'input OutputMode,
    pub planned: &'input [PlannedReport],
    pub sources: &'input BTreeMap<String, SourceRead>,
    pub status: &'input [DiagnosticEvent],
    pub stdout_report: bool,
    pub workspace: &'input Path,
}

pub(crate) type Snapshots = BTreeMap<(Snapshot, String), String>;

fn missing(path: &str) -> ReportError {
    ReportError::MissingSnapshot {
        path: path.to_owned(),
    }
}

fn snapshot_bytes(
    workspace: &Path,
    collected: &Collected,
    sources: &BTreeMap<String, SourceRead>,
    snapshot: Snapshot,
    path: &str,
) -> Result<Vec<u8>, ReportError> {
    let digests = match snapshot {
        Snapshot::Initial => &collected.original_digests,
        Snapshot::Terminal => &collected.terminal_digests,
    };
    let expected = digests.get(path).ok_or_else(|| missing(path))?;
    let mut candidates: Vec<Vec<u8>> = Vec::new();
    let read_error = match fs::read(workspace.join(path)) {
        Ok(bytes) => {
            candidates.push(bytes);
            None
        }
        Err(error) => Some(error),
    };
    if let Some(SourceRead::Bytes(original)) = sources.get(path) {
        candidates.push(original.clone());
        if snapshot == Snapshot::Terminal
            && let Some(change) = collected.changes.iter().find(|change| change.path == path)
            && let Some(bytes) = apply_to_bytes(original, &change.edits)
        {
            candidates.push(bytes);
        }
    }
    if candidates.is_empty()
        && let Some(error) = read_error
    {
        return Err(ReportError::UnreadableSnapshot {
            path: path.to_owned(),
            reason: error.to_string(),
        });
    }
    candidates
        .into_iter()
        .find(|bytes| digest(bytes) == *expected)
        .ok_or_else(|| ReportError::StaleSnapshot {
            path: path.to_owned(),
        })
}

fn utf8_prefix(bytes: &[u8]) -> String {
    bytes
        .utf8_chunks()
        .next()
        .map_or("", |chunk| chunk.valid())
        .to_owned()
}

fn load_snapshots(
    workspace: &Path,
    collected: &Collected,
    sources: &BTreeMap<String, SourceRead>,
    status: &[DiagnosticEvent],
) -> (Snapshots, Result<(), ReportError>) {
    let mut needed: BTreeSet<(Snapshot, &str)> = BTreeSet::new();
    for finding in status {
        if let (Some(path), Some(_)) = (&finding.path, finding.range) {
            let _unused1 = needed.insert((finding.snapshot, path.as_str()));
        }
    }
    let mut snapshots = Snapshots::new();
    for (snapshot, path) in needed {
        let text = snapshot_bytes(workspace, collected, sources, snapshot, path)
            .map(|bytes| utf8_prefix(&bytes));
        match text {
            Ok(text) => {
                let _unused2 = snapshots.insert((snapshot, path.to_owned()), text);
            }
            Err(error) => return (snapshots, Err(error)),
        }
    }
    let optional: BTreeSet<(Snapshot, &str)> = status
        .iter()
        .flat_map(|finding| {
            finding.related.iter().filter_map(|item| {
                let path = item.path.as_deref()?;
                let _unused3 = item.range?;
                Some((finding.snapshot, path))
            })
        })
        .collect();
    for (snapshot, path) in optional {
        if snapshots.contains_key(&(snapshot, path.to_owned())) {
            continue;
        }
        let text = snapshot_bytes(workspace, collected, sources, snapshot, path)
            .ok()
            .map(|bytes| utf8_prefix(&bytes));
        if let Some(text) = text {
            let _unused4 = snapshots.insert((snapshot, path.to_owned()), text);
        }
    }
    (snapshots, Ok(()))
}

pub(crate) fn verified_snapshots(
    workspace: &Path,
    collected: &Collected,
    sources: &BTreeMap<String, SourceRead>,
    status: &[DiagnosticEvent],
) -> Snapshots {
    let mut needed: BTreeSet<(Snapshot, &str)> = BTreeSet::new();
    for finding in status {
        if let (Some(path), Some(_)) = (&finding.path, finding.range) {
            let _unused5 = needed.insert((finding.snapshot, path.as_str()));
        }
        for item in &finding.related {
            if let (Some(path), Some(_)) = (&item.path, item.range) {
                let _unused6 = needed.insert((finding.snapshot, path.as_str()));
            }
        }
    }
    needed
        .into_iter()
        .filter_map(|(snapshot, path)| {
            let bytes = snapshot_bytes(workspace, collected, sources, snapshot, path).ok()?;
            Some(((snapshot, path.to_owned()), utf8_prefix(&bytes)))
        })
        .collect()
}

pub(crate) fn write_standard_reports(
    inputs: &StandardReports<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<bool, i32> {
    let StandardReports {
        workspace,
        collected,
        sources,
        status,
        planned,
        output,
        stdout_report,
    } = *inputs;
    let mut reports_ok = true;
    let mut failures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for item in &collected.unstable {
        for tool in &item.tools {
            failures
                .entry(tool.clone())
                .or_default()
                .push(item.describe());
        }
    }
    for report in planned {
        let (snapshots, snapshot_result) = load_snapshots(workspace, collected, sources, status);
        let document = match snapshot_result {
            Err(error) => Err(error),
            Ok(()) => render_sarif_with_failures(
                &collected.tools,
                status,
                &snapshots,
                collected.complete,
                &failures,
            ),
        };
        match document {
            Ok(document) => {
                if let Err(error) =
                    write_report_document(out, workspace, &report.destination, &document)
                {
                    reports_ok = false;
                    report_write_failed(out, err, *output, report.format.name(), &error)?;
                    continue;
                }
                if *output == OutputMode::Json {
                    emit_built(
                        out,
                        report_event(
                            report.format.name(),
                            report.destination.display(),
                            collected.complete,
                        ),
                    )?;
                } else if matches!(output, OutputMode::Text { .. }) && !stdout_report {
                    check_stdout_write(writeln!(
                        out,
                        "Wrote {} report to {}.",
                        report.format.name(),
                        report.destination.display()
                    ))?;
                } else if *output == OutputMode::Diff {
                    dx_output::write_stderr(
                        err,
                        format_args!(
                            "Wrote {} report to {}.\n",
                            report.format.name(),
                            report.destination.display()
                        ),
                    );
                }
            }
            Err(error) => {
                reports_ok = false;
                report_failed(
                    out,
                    err,
                    *output,
                    &format!("failed to render SARIF report: {error}"),
                    sarif_render_next(&error),
                )?;
            }
        }
    }
    Ok(reports_ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_exec_core::common::FileChange;
    use dx_output::Severity;

    const ORIGINAL: &[u8] = "\u{e9} = 1\r\nbad\r\n".as_bytes();

    const TERMINAL: &str = "\u{e9} = 1\r\n";
    fn finding(snapshot: Snapshot, start: u64) -> DiagnosticEvent {
        DiagnosticEvent {
            path: Some("a.py".to_owned()),
            range: Some((start, start + 1)),
            snapshot,
            ..DiagnosticEvent::new(Severity::Warning, "lint", "m")
        }
    }

    fn collected() -> Collected {
        Collected {
            checked: BTreeSet::new(),
            tools: vec!["lint".to_owned()],
            targets: BTreeSet::new(),
            initial: Vec::new(),
            mixed_originals: BTreeSet::new(),
            terminal: Vec::new(),
            changes: vec![FileChange {
                path: "a.py".to_owned(),
                original_digest: digest(ORIGINAL),
                edits: vec![(9, ORIGINAL.len() as u64, String::new())],
            }],
            terminal_digests: BTreeMap::from([("a.py".to_owned(), digest(TERMINAL.as_bytes()))]),
            original_digests: BTreeMap::from([("a.py".to_owned(), digest(ORIGINAL))]),
            conflicts: Vec::new(),
            deferred: BTreeSet::new(),
            filtered: BTreeSet::new(),
            follow_on: BTreeSet::new(),
            unstable: Vec::new(),
            complete: true,
            problems: Vec::new(),
            quiet: BTreeSet::new(),
            skip_notes: BTreeMap::new(),
            skipped: Vec::new(),
            unfit: Vec::new(),
        }
    }

    fn sources() -> BTreeMap<String, SourceRead> {
        BTreeMap::from([("a.py".to_owned(), SourceRead::Bytes(ORIGINAL.to_vec()))])
    }

    #[test]
    fn check_reads_the_unchanged_original_even_when_the_candidate_differs() {
        let workspace = dx_test_scratch::tempdir("dx-exec-quality-test-reports-check-");
        fs::write(workspace.path().join("a.py"), ORIGINAL).expect("write");
        let status = [finding(Snapshot::Initial, 9)];
        let (snapshots, result) =
            load_snapshots(workspace.path(), &collected(), &sources(), &status);
        result.unwrap();
        assert_eq!(
            snapshots
                .get(&(Snapshot::Initial, "a.py".to_owned()))
                .map(String::as_bytes),
            Some(ORIGINAL)
        );
    }

    #[test]
    fn applied_run_keeps_original_and_terminal_versions_apart() {
        let workspace = dx_test_scratch::tempdir("dx-exec-quality-test-reports-applied-");
        fs::write(workspace.path().join("a.py"), TERMINAL).expect("write");
        let status = [
            finding(Snapshot::Initial, 9),
            finding(Snapshot::Terminal, 0),
        ];
        let (snapshots, result) =
            load_snapshots(workspace.path(), &collected(), &sources(), &status);
        result.unwrap();
        assert_eq!(snapshots.len(), 2);
        assert_eq!(
            snapshots[&(Snapshot::Initial, "a.py".to_owned())].as_bytes(),
            ORIGINAL
        );
        assert_eq!(
            snapshots[&(Snapshot::Terminal, "a.py".to_owned())],
            TERMINAL
        );
    }

    #[test]
    fn a_source_that_is_not_utf8_is_read_up_to_its_first_bad_byte() {
        let workspace = dx_test_scratch::tempdir("dx-exec-quality-test-reports-latin1-");
        let latin_1 = b"use strict;\n# K\xf8ge\n";
        fs::write(workspace.path().join("a.py"), latin_1).expect("write");
        let mut collected = collected();
        let _original = collected
            .original_digests
            .insert("a.py".to_owned(), digest(latin_1));
        let status = [finding(Snapshot::Initial, 15)];
        let (snapshots, result) =
            load_snapshots(workspace.path(), &collected, &BTreeMap::new(), &status);
        result.unwrap();
        assert_eq!(
            snapshots[&(Snapshot::Initial, "a.py".to_owned())],
            "use strict;\n# K"
        );
    }

    #[test]
    fn intervening_edit_is_refused() {
        let workspace = dx_test_scratch::tempdir("dx-exec-quality-test-reports-edited-");
        fs::write(workspace.path().join("a.py"), "other\n").expect("write");
        let status = [finding(Snapshot::Terminal, 0)];
        let (_, result) = load_snapshots(workspace.path(), &collected(), &BTreeMap::new(), &status);
        assert_eq!(
            result,
            Err(ReportError::StaleSnapshot {
                path: "a.py".to_owned()
            })
        );
    }

    #[test]
    fn missing_digest_is_refused() {
        let workspace = dx_test_scratch::tempdir("dx-exec-quality-test-reports-nodigest-");
        fs::write(workspace.path().join("a.py"), ORIGINAL).expect("write");
        let mut collected = collected();
        collected.original_digests.clear();
        let status = [finding(Snapshot::Initial, 9)];
        let (_, result) = load_snapshots(workspace.path(), &collected, &sources(), &status);
        assert_eq!(
            result,
            Err(ReportError::MissingSnapshot {
                path: "a.py".to_owned()
            })
        );
    }
}
