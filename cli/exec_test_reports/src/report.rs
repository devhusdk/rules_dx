use super::{
    BTreeMap, BufReader, CellAccount, Destination, Invocation, JunitCase, NoticeEvent, OutputMode,
    Path, QueryRunner, Sources, StandardFormat, Streamed, TestCounts, TestEvents, TestOutcome,
    WorkflowVerb, Write, collect_test_events, emit_built, filtered_notice, is_failed, notice_event,
    output_locations, render_junit, report_event, report_failed, report_write_failed,
    test_outcome_event, write_report_document,
};
use core::fmt::Write as _;
use core::iter;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::check_stdout_write;
use dx_exec_core::failure::{report_next, report_problems};
use dx_lcov::Disposition;
use dx_lcov::LcovError;
use std::fs;
use std::fs::File;

pub(super) const TEXT_CASE_LIMIT: usize = 3;

pub(super) const WORST_FILES: usize = 10;

pub(super) struct ReportSink<'a> {
    pub(super) err: &'a mut dyn Write,
    pub(super) out: &'a mut dyn Write,
    pub(super) output: OutputMode,
    pub(super) stdout_report: bool,
    pub(super) workspace: &'a Path,
}

impl ReportSink<'_> {
    pub(super) fn failed(&mut self, detail: &str, next: &str) -> Result<(), i32> {
        report_failed(self.out, self.err, self.output, detail, next)
    }

    pub(super) fn write(
        &mut self,
        name: &str,
        destination: &Destination,
        document: &str,
        complete: bool,
    ) -> Result<bool, i32> {
        if let Err(error) = write_report_document(self.out, self.workspace, destination, document) {
            report_write_failed(self.out, self.err, self.output, name, &error)?;
            return Ok(false);
        }
        if self.output == OutputMode::Json {
            emit_built(
                self.out,
                report_event(name, destination.display(), complete),
            )?;
        } else if matches!(self.output, OutputMode::Text { .. }) && !self.stdout_report {
            check_stdout_write(writeln!(
                self.out,
                "Wrote {name} report to {}.",
                destination.display()
            ))?;
        }
        Ok(true)
    }
}

pub(super) fn emit_outcomes(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    reported: &[TestOutcome],
    filtered: &[dx_bep::UnbuiltTest],
    streamed: &Streamed,
) -> Result<TestCounts, i32> {
    let mut counts = TestCounts::default();
    if output == OutputMode::Json {
        for outcome in reported {
            let passed = outcome.evidence_complete
                && matches!(
                    outcome.outcome.as_str(),
                    "passed" | "passed_after_retry" | "no_cases"
                );
            if !outcome.superseded && passed {
                counts.passed += 1;
                if outcome.cached == Some(true) {
                    counts.cached += 1;
                }
                if outcome.outcome == "no_cases" {
                    counts.no_cases += 1;
                }
            } else if !outcome.superseded && is_failed(&outcome.outcome) {
                counts.failed += 1;
            } else if !outcome.superseded
                && matches!(outcome.outcome.as_str(), "skipped" | "filtered")
            {
                counts.skipped += 1;
            }
            if !streamed.contains(outcome) {
                emit_outcome(output, out, err, outcome)?;
            }
        }
        filtered_notice(output, out, err, filtered)?;
    } else if matches!(output, OutputMode::Text { .. }) {
        filtered_notice(output, out, err, filtered)?;
        for outcome in reported
            .iter()
            .filter(|outcome| !streamed.contains(outcome))
        {
            emit_outcome(output, out, err, outcome)?;
        }
    }
    Ok(counts)
}

pub(super) fn emit_outcome(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    outcome: &TestOutcome,
) -> Result<(), i32> {
    if output == OutputMode::Json {
        let quiet = outcome.evidence_complete
            && (outcome.outcome == "passed"
                || (outcome.outcome == "no_cases" && !outcome.superseded))
            || outcome.outcome == "skipped";
        if !quiet {
            emit_built(out, test_outcome_event(outcome))?;
        }
    } else if matches!(output, OutputMode::Text { .. }) {
        if outcome.outcome == "passed_after_retry" {
            let attempt = outcome
                .attempt
                .map(|attempt| format!(" (attempt {attempt})"))
                .unwrap_or_default();
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: flaky success (passed after retry): {}{attempt}\n",
                    outcome.target
                ),
            );
        }
        if !outcome.superseded && is_failed(&outcome.outcome) {
            write_failed_line(err, outcome);
        }
    }
    Ok(())
}

pub(super) fn write_failed_line(err: &mut dyn Write, outcome: &TestOutcome) {
    let failing: Vec<&str> = outcome
        .cases
        .iter()
        .filter(|case| case.outcome == "failed" || case.outcome == "error")
        .map(|case| case.name.as_str())
        .collect();
    let mut line = format!("dx: failed: {}", outcome.target);
    if !failing.is_empty() {
        line.push_str(": ");
        line.push_str(
            &failing
                .iter()
                .take(TEXT_CASE_LIMIT)
                .copied()
                .collect::<Vec<_>>()
                .join(", "),
        );
        if failing.len() > TEXT_CASE_LIMIT {
            write!(line, " and {} more", failing.len() - TEXT_CASE_LIMIT).unwrap_or_default();
        }
    }
    if let Some(log) = outcome.log_path.as_ref() {
        write!(line, " (log: {log})").unwrap_or_default();
    }
    line.push('\n');
    if let Some(tail) = outcome.log_tail.as_ref() {
        for log_line in tail.lines() {
            writeln!(line, "  {log_line}").unwrap_or_default();
        }
    }
    dx_output::write_stderr(err, format_args!("{line}"));
}

pub(super) fn render_report(
    verb: WorkflowVerb,
    suites: &[(String, Vec<JunitCase>)],
    lcov_documents: &[String],
    detail: &str,
    format: StandardFormat,
    sources_document: Option<&str>,
) -> Result<String, DxError> {
    if format == StandardFormat::Sources {
        return match sources_document {
            Some(document) if detail.is_empty() => Ok(document.to_owned()),
            _ => Err(DxError::failure(if detail.is_empty() {
                "no coverage source account is available"
            } else {
                detail
            })),
        };
    }
    match verb {
        WorkflowVerb::Test => {
            render_junit(suites).map_err(|error| DxError::failure(error.to_string()))
        }
        WorkflowVerb::Coverage => {
            if lcov_documents.is_empty() && !detail.is_empty() {
                Err(DxError::failure(detail))
            } else if lcov_documents.is_empty() {
                Ok(String::new())
            } else {
                let mut combined = lcov_documents.join("\n");
                if !combined.ends_with('\n') {
                    combined.push('\n');
                }
                Ok(combined)
            }
        }
        WorkflowVerb::Build
        | WorkflowVerb::Bench
        | WorkflowVerb::Run
        | WorkflowVerb::Fetch
        | WorkflowVerb::Vendor => Err(DxError::failure(detail)), // LCOV_EXCL_LINE - reason: defensive arm, issue: 1055
    }
}

pub(super) fn announce_incomplete(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    detail: &str,
) -> Result<(), i32> {
    if detail.is_empty() {
        return Ok(());
    }
    if output == OutputMode::Json {
        emit_built(
            out,
            dx_output::error_event(ErrorCode::IncompleteResults, detail, None, None, None),
        )?;
    } else {
        report_problems(err, ErrorCode::IncompleteResults, &[detail.to_owned()]);
    }
    Ok(())
}

pub(super) fn coverage_threshold(
    minimum: Option<u32>,
    account: Option<&CellAccount>,
    sources: &Sources,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<bool, i32> {
    let Some(minimum) = minimum else {
        return Ok(true);
    };
    let Some(account) = account else {
        return Ok(false);
    };
    let covered = account.covered_lines;
    let eligible = account.eligible_lines;
    let errors = sources.invalid.len() + account.errors.len();
    let threshold_ok = errors == 0 && account.meets(minimum);
    let lines = if eligible > 0 {
        let percent = percent_text(covered, eligible, 2);
        format!("coverage {percent}% ({covered}/{eligible} lines)")
    } else {
        format!("coverage ({covered}/{eligible} lines)")
    };
    let cell = &account.cell;
    let summary = if errors > 0 {
        let noun = if errors == 1 { "gap" } else { "gaps" };
        format!(
            "{lines} on {cell} has {errors} coverage source {noun} (see {}); minimum {minimum}% (coverage_below_minimum)",
            ErrorCode::CoverageSourcesIncomplete.name()
        )
    } else if eligible == 0 {
        format!("no executable lines in the owned sources on {cell} (coverage_below_minimum)")
    } else if threshold_ok {
        format!("{lines} meets minimum {minimum}% on {cell}")
    } else {
        format!("{lines} below minimum {minimum}% on {cell} (coverage_below_minimum)")
    };
    if output == OutputMode::Json {
        if !threshold_ok {
            emit_built(
                out,
                dx_output::error_event(ErrorCode::CoverageBelowMinimum, &summary, None, None, None),
            )?;
        }
    } else {
        dx_output::write_stderr(err, format_args!("dx: {summary}\n"));
        if errors == 0 && !threshold_ok {
            report_next(err, ErrorCode::CoverageBelowMinimum);
        }
    }
    Ok(threshold_ok)
}

pub(crate) fn percent_text(part: u64, whole: u64, places: usize) -> String {
    let scale = (0..places).fold(1u128, |scale, _| scale * 10);
    let whole = u128::from(whole).max(1);
    let scaled = (u128::from(part) * 100 * scale * 2 + whole) / (whole * 2);
    format!("{}.{:0places$}", scaled / scale, scaled % scale)
}

pub(super) fn coverage_summary(
    account: &CellAccount,
    show_total: bool,
    output: OutputMode,
    err: &mut dyn Write,
) {
    let OutputMode::Text { quiet: false } = output else {
        return;
    };
    let covered = account.covered_lines;
    let eligible = account.eligible_lines;
    if show_total {
        if eligible > 0 {
            let percent = percent_text(covered, eligible, 1);
            dx_output::write_stderr(
                err,
                format_args!("dx: coverage {percent}% ({covered}/{eligible} lines)\n"),
            );
        } else {
            dx_output::write_stderr(err, format_args!("dx: coverage (0/0 lines)\n"));
        }
    }
    let mut worst: Vec<(&String, u64, u64)> = account
        .file_lines
        .iter()
        .filter(|(_, (file_covered, file_eligible))| file_covered < file_eligible)
        .map(|(path, (file_covered, file_eligible))| (path, *file_covered, *file_eligible))
        .collect();
    worst.sort_by(|first, second| {
        (first.1 * second.2)
            .cmp(&(second.1 * first.2))
            .then((second.2 - second.1).cmp(&(first.2 - first.1)))
            .then(first.0.cmp(second.0))
    });
    if worst.is_empty() {
        return;
    }
    dx_output::write_stderr(err, format_args!("dx: least covered files:\n"));
    for (path, file_covered, file_eligible) in worst.into_iter().take(WORST_FILES) {
        let percent = percent_text(file_covered, file_eligible, 1);
        dx_output::write_stderr(
            err,
            format_args!("  {percent:>5}%  {file_covered}/{file_eligible}  {path}\n"),
        );
    }
}

pub(super) fn account_sources(
    sources: &Sources,
    lcov_documents: &[String],
    targets: &[String],
    workspace: &Path,
) -> CellAccount {
    let in_scope = |path: &str| dx_lcov::in_scope(targets, path);
    dx_lcov::account(&sources.manifests, lcov_documents, &in_scope, &|path| {
        fs::read(workspace.join(path))
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|error| LcovError::Io {
                message: format!("{path}: {error}"),
            })
    })
}

fn passes(sources: &Sources, account: &CellAccount, minimum: Option<u32>) -> bool {
    sources.invalid.is_empty() && account.meets(minimum.unwrap_or(0))
}

pub(super) fn sources_report(
    sources: &Sources,
    account: &CellAccount,
    minimum: Option<u32>,
) -> String {
    let owned: BTreeMap<&str, &str> = account
        .files
        .iter()
        .map(|(path, disposition)| {
            let name = match disposition {
                Disposition::Eligible => "eligible",
                Disposition::Support => "support",
                Disposition::Excluded => "excluded",
                Disposition::Unsupported => "unsupported",
            };
            (path.as_str(), name)
        })
        .chain(account.absent.iter().map(|path| (path.as_str(), "absent")))
        .collect();
    let errors: Vec<&String> = sources.invalid.iter().chain(&account.errors).collect();
    let candidate = sources
        .candidate
        .as_ref()
        .map(|found| serde_json::json!({"sha": found.sha, "dirty": found.dirty}));
    let document = serde_json::json!({
        "record_version": 3i32,
        "status": if passes(sources, account, minimum) { "pass" } else { "fail" },
        "minimum": minimum,
        "covered_lines": account.covered_lines,
        "eligible_lines": account.eligible_lines,
        "lines": account.file_lines,
        "cell": account.cell,
        "candidate": candidate,
        "collector": sources.collector,
        "owned": owned,
        "absent": account.absent,
        "orphans": account.orphans,
        "errors": errors,
    });
    let mut text = serde_json::to_string_pretty(&document).unwrap_or_default();
    text.push('\n');
    text
}

pub(super) fn coverage_sources(
    sources: &Sources,
    account: &CellAccount,
    output: OutputMode,
    enforce: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<bool, i32> {
    let errors: Vec<&String> = sources.invalid.iter().chain(&account.errors).collect();
    let coverage = iter::once(NoticeEvent::info(
        NoticeCode::CoverageSources,
        account.summary(),
    ))
    .chain(
        sources
            .tracked_unavailable
            .iter()
            .map(|why| NoticeEvent::warning(NoticeCode::CoverageSources, why.clone())),
    );
    for notice in coverage {
        match output {
            OutputMode::Json => emit_built(out, notice_event(&notice))?,
            OutputMode::Text { .. } => {
                dx_output::write_stderr(err, format_args!("dx: {}\n", notice.message));
            }
            OutputMode::Diff => {}
        }
    }
    let code = ErrorCode::CoverageSourcesIncomplete;
    for message in &errors {
        match output {
            OutputMode::Json if enforce => {
                emit_built(out, dx_output::error_event(code, message, None, None, None))?;
            }
            OutputMode::Json => {
                let notice = NoticeEvent::warning(code, (*message).clone());
                emit_built(out, notice_event(&notice))?;
            }
            OutputMode::Text { .. } => {
                dx_output::write_stderr(err, format_args!("dx: {}: {message}\n", code.name()));
            }
            OutputMode::Diff => {}
        }
    }
    if enforce && !errors.is_empty() && matches!(output, OutputMode::Text { .. }) {
        report_next(err, code);
    }
    Ok(errors.is_empty())
}

pub(super) fn coverage_event(
    sources: &Sources,
    account: &CellAccount,
    minimum: Option<u32>,
    output: OutputMode,
    out: &mut dyn Write,
) -> Result<(), i32> {
    if output != OutputMode::Json {
        return Ok(());
    }
    let errors = (sources.invalid.len() + account.errors.len()) as u64;
    let event = dx_output::CoverageEvent {
        cell: account.cell.clone(),
        covered_lines: account.covered_lines,
        eligible_lines: account.eligible_lines,
        raw_lines: account.raw_lines,
        excluded_lines: account.excluded_lines,
        eligible_files: account.eligible_files,
        support_files: account.support_files,
        excluded_files: account.excluded_files,
        unsupported_files: account.unsupported_files,
        minimum,
        passed: passes(sources, account, minimum),
        errors,
        dx_version: dx_adopt::DX_VERSION.to_owned(),
        sha: sources.candidate.as_ref().map(|found| found.sha.clone()),
        dirty: sources.candidate.as_ref().is_some_and(|found| found.dirty),
        collector: sources.collector.clone(),
    };
    emit_built(out, dx_output::coverage_event(&event))
}

pub(super) fn read_events(
    invocation: &Invocation,
    workspace: &Path,
    verb: WorkflowVerb,
    bep: &Path,
    bazel_code: i32,
    query_runner: &dyn QueryRunner,
) -> Result<(TestEvents, Option<String>), DxError> {
    let file = match File::open(bep) {
        Ok(file) => file,
        Err(error) if bazel_code != 0i32 => {
            return Ok((
                TestEvents::default(),
                Some(format!("build events are unavailable: {error}")),
            ));
        }
        Err(error) => {
            return Err(DxError::failure(format!(
                "failed to read build events: {error}"
            )));
        }
    };
    match collect_test_events(BufReader::new(file), || {
        Some(output_locations(invocation, workspace, verb, query_runner))
    }) {
        Ok(events) => match events.problem.clone() {
            Some(problem) if bazel_code == 0 => {
                Err(DxError::failure(format!("invalid build events: {problem}")))
            }
            Some(problem) => Ok((events, Some(format!("build events end early: {problem}")))),
            None => Ok((events, None)),
        },
        Err(error) if bazel_code != 0 => Ok((
            TestEvents::default(),
            Some(format!("invalid build events: {error}")),
        )),
        Err(error) => Err(DxError::failure(format!("invalid build events: {error}"))),
    }
}
