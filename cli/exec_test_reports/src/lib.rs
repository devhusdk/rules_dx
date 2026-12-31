extern crate alloc;

mod account;
pub use account::{CASE_EVENT_LIMIT, CASE_MESSAGE_LIMIT};
mod changed_coverage;
mod collect;
mod coverage_candidate;
mod live;
mod missing_data;
mod report;
#[cfg(test)]
#[path = "test_reports_tests.rs"]
mod tests;
use crate::changed_coverage::ChangedGate;
use crate::coverage_candidate::{Candidate, Unavailable, candidate, tracked_orphans};
use alloc::collections::BTreeMap;
use core::slice;
use dx_bep::{
    ArtifactReader, Foreign, OutputLocations, TestEvents, TestResultFile, TestResultRecord,
    collect_test_events,
};
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::stdio::counted;
use dx_exec_core::common;
use dx_exec_core::common::{
    BAZEL_NO_TESTS, bazel_exit_event, bazel_failure_code, bep_error_code, collect_output_account,
    emit_built, emit_event, kept_child, report_dx_error, report_failed, report_write_failed,
    write_report_document,
};
use dx_exec_core::failure::{Failure, report_bazel_next, report_failure, report_next};
use dx_exec_core::guidance::{EVIDENCE_GAP_NEXT, REPORT_BUG_NEXT};
use dx_exec_reports::build_failures::report_own_build_failures;
use dx_exec_reports::failure_reports::write_failure_reports;
use dx_exec_reports::skipped_targets::skipped_notice;
use dx_lcov::{
    CellAccount, SOURCES_OUTPUT_GROUP, SourceManifest, parse_source_manifest, render_lcov,
};
use dx_output::Severity;

use account::BAZEL_TESTS_FAILED;
use account::{
    CoverageKey, Evidence, REPORT_ARTIFACTS, Summaries, account_stream, attach_log, coverage_key,
    evidence_gap, filtered_notice, final_coverage_attempts, is_coverage_file, is_coverage_output,
    is_failed, mark_superseded_attempts, outcome_for, parse_cases, read_or_record, result_where,
    results_document, stable_exec_path, summary_statuses, tally_cases,
};
pub use account::{TestReportsRequest, output_locations};
pub use changed_coverage::changed_lines;
use collect::{
    Collected, Sources, announce_empty_coverage, announce_no_collector, collect_lcov,
    collect_sources, collect_test_xml,
};
use dx_output::{
    ActionCounts, FinishedCounts, NoticeEvent, OutputMode, TestCase, TestCounts, TestOutcome,
    command_finished, notice_event, report_event, test_outcome_event, test_result_record,
};
use dx_plan::args::Invocation;
use dx_plan::plan::WorkflowVerb;
use dx_plan::reports::{
    Destination, JunitCase, JunitMessage, PlannedReport, ReportError, StandardFormat,
    junit_infrastructure_case, parse_test_xml, read_lcov, render_junit,
};
use dx_plan::resolve::{QueryRunner, run_label_query_file};
pub use live::{LiveTests, Streamed};
use std::io::{BufReader, Write};
use std::path::Path;

use report::{
    ReportSink, account_sources, announce_incomplete, coverage_event, coverage_sources,
    coverage_summary, coverage_threshold, emit_outcome, emit_outcomes, read_events, render_report,
    sources_report,
};

const WORKSPACE_TESTS: &str = r#"tests(//...) except attr(tags, "[\[ ]manual[,\]]", tests(//...))"#;

struct Ctx<'input> {
    bazel_code: i32,
    bep: &'input Path,
    excluded: &'input [String],
    invocation: &'input Invocation,
    joined: Option<&'input Foreign>,
    query_runner: &'input dyn QueryRunner,
    streamed: &'input Streamed,
    targets: &'input [String],
    verb: WorkflowVerb,
    whole_repo: bool,
    workspace: &'input Path,
}

struct RunInputs<'input> {
    actions: Option<ActionCounts>,
    failure_reports_ok: bool,
    planned_reports: &'input [PlannedReport],
    results_reports: &'input [PlannedReport],
    run_id: &'input str,
    stdout_report: bool,
}

struct Gathered {
    all_filtered: bool,
    complete: bool,
    detail: String,
    empty_coverage: usize,
    events: TestEvents,
    explained: bool,
    lcov: String,
    no_collector: Vec<(String, String)>,
    reported: Vec<TestOutcome>,
    sources: Sources,
    suites: Vec<(String, Vec<JunitCase>)>,
}

struct Emitted {
    counts: TestCounts,
    gates_ok: bool,
    reports_ok: bool,
}

struct PlannedRun<'input> {
    complete: bool,
    detail: &'input str,
    lcov: &'input str,
    sources_document: Option<&'input str>,
    suites: &'input [(String, Vec<JunitCase>)],
    verb: WorkflowVerb,
}

struct CoverageInputs<'input> {
    account: Option<&'input CellAccount>,
    invocation: &'input Invocation,
    lcov: &'input [String],
    query_runner: &'input dyn QueryRunner,
    sources: &'input Sources,
    verb: WorkflowVerb,
    workspace: &'input Path,
}

#[inline]
#[must_use]
pub fn execute_test_reports(request: TestReportsRequest<'_>) -> i32 {
    let TestReportsRequest {
        invocation,
        joined,
        workspace,
        out,
        err,
        verb,
        bep,
        excluded,
        planned_reports,
        failure_reports,
        results_reports,
        run_id,
        stdout_report,
        bazel_code,
        query_runner,
        results_complete,
        actions,
        whole_repo,
        streamed,
        targets,
    } = request;
    let ctx = Ctx {
        bazel_code,
        bep,
        excluded,
        invocation,
        joined,
        query_runner,
        streamed,
        targets,
        verb,
        whole_repo,
        workspace,
    };
    let (failure_count, failure_reports_ok) = match failure_phase(&ctx, failure_reports, out, err) {
        Ok(phase) => phase,
        Err(code) => return code,
    };
    let gathered = match gather(&ctx, failure_count, out, err) {
        Ok(gathered) => gathered,
        Err(code) => return code,
    };
    let run = RunInputs {
        actions,
        failure_reports_ok,
        planned_reports,
        results_reports,
        run_id,
        stdout_report,
    };
    let Some(mut gathered) = gathered else {
        return finish_without_tests(&ctx, &run, results_complete, out, err);
    };
    let emitted = match emit_phase(&ctx, &run, &mut gathered, out, err) {
        Ok(emitted) => emitted,
        Err(code) => return code,
    };
    *results_complete = gathered.complete && emitted.reports_ok;
    finish(&ctx, &run, &gathered, &emitted, out, err)
}

#[inline]
#[must_use]
pub fn report_without_tests(request: TestReportsRequest<'_>) -> i32 {
    let TestReportsRequest {
        invocation,
        joined,
        workspace,
        out,
        err,
        verb,
        bep,
        excluded,
        planned_reports,
        results_reports,
        run_id,
        stdout_report,
        query_runner,
        results_complete,
        actions,
        whole_repo,
        streamed,
        targets,
        ..
    } = request;
    let ctx = Ctx {
        bazel_code: BAZEL_NO_TESTS,
        bep,
        excluded,
        invocation,
        joined,
        query_runner,
        streamed,
        targets,
        verb,
        whole_repo,
        workspace,
    };
    let run = RunInputs {
        actions,
        failure_reports_ok: true,
        planned_reports,
        results_reports,
        run_id,
        stdout_report,
    };
    finish_without_tests(&ctx, &run, results_complete, out, err)
}

fn gather(
    ctx: &Ctx<'_>,
    failure_count: usize,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Option<Gathered>, i32> {
    let Ctx {
        invocation,
        workspace,
        verb,
        bep,
        bazel_code,
        query_runner,
        whole_repo,
        joined,
        excluded,
        ..
    } = *ctx;
    let read = read_events(invocation, workspace, verb, bep, bazel_code, query_runner);
    let sources = if verb == WorkflowVerb::Coverage && read.is_ok() {
        let mut sources = collect_sources(bep, workspace, excluded);
        if bazel_code != 0i32 && bazel_code != BAZEL_TESTS_FAILED {
            sources.missing.clear();
        }
        sources
    } else {
        Sources::default()
    };
    common::remove_scratch(bep);
    let (mut events, stream_problem) = match read {
        Ok(read) => read,
        Err(error) => {
            return Err(report_dx_error(
                invocation.output,
                out,
                err,
                bep_error_code(&error),
                &error,
            ));
        }
    };
    if joined.is_some() {
        events.filtered.clear();
    }
    let mut all_filtered = false;
    if verb == WorkflowVerb::Test
        && bazel_code == BAZEL_NO_TESTS
        && whole_repo
        && failure_count == 0
        && events.results.is_empty()
        && events.skipped.is_empty()
        && events.gaps.is_empty()
    {
        all_filtered = !events.filtered.is_empty() || has_tests(ctx, out, err)?;
        if !all_filtered {
            return Ok(None);
        }
    }
    let reader = REPORT_ARTIFACTS;
    let mut evidence = Evidence::default();
    if let Some(problem) = stream_problem {
        evidence.record(problem);
    }
    let summaries = summary_statuses(&events);
    let Collected {
        mut suites,
        lcov,
        sources,
        mut reported,
        gap,
        no_collector,
        empty_coverage,
        follow_on,
    } = if verb == WorkflowVerb::Test {
        collect_test_xml(&events, &summaries, &reader, evidence, all_filtered, err)
    } else {
        collect_lcov(&events, &summaries, &reader, evidence, sources, err)
    };
    let complete =
        (bazel_code == 0i32 || bazel_code == BAZEL_TESTS_FAILED || all_filtered) && gap.is_none();
    let detail = gap.unwrap_or_default();
    let nothing_ran = failure_count > 0 && events.results.is_empty();
    if verb == WorkflowVerb::Test && !complete && !nothing_ran {
        suites.push(junit_infrastructure_case(&detail));
    }
    mark_superseded_attempts(&mut reported);
    Ok(Some(Gathered {
        all_filtered,
        complete,
        detail,
        empty_coverage,
        events,
        explained: failure_count > 0 && follow_on,
        lcov: render_lcov(&lcov),
        no_collector,
        reported,
        sources,
        suites,
    }))
}

fn has_tests(ctx: &Ctx<'_>, out: &mut dyn Write, err: &mut dyn Write) -> Result<bool, i32> {
    run_label_query_file(
        WORKSPACE_TESTS,
        "//...",
        ctx.workspace,
        ctx.query_runner,
        &ctx.invocation.bazel_startup_options,
    )
    .map(|tests| !tests.is_empty())
    .map_err(|error| report_failure(ctx.invocation.output, out, err, &Failure::resolve(&error)))
}

fn emit_phase(
    ctx: &Ctx<'_>,
    run: &RunInputs<'_>,
    gathered: &mut Gathered,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Emitted, i32> {
    let Ctx {
        invocation,
        workspace,
        verb,
        bazel_code,
        query_runner,
        whole_repo,
        streamed,
        targets,
        ..
    } = *ctx;
    let Gathered {
        events,
        suites,
        lcov,
        sources,
        reported,
        no_collector,
        empty_coverage,
        complete,
        detail,
        explained,
        ..
    } = gathered;
    let complete_outcome = *complete;
    let counts = emit_outcomes(
        invocation.output,
        out,
        err,
        reported,
        &events.filtered,
        streamed,
    )
    .map_err(|exit| kept_child(err, bazel_code, exit))?;
    skipped_notice(invocation.output, None, out, err, &events.skipped)
        .map_err(|exit| kept_child(err, bazel_code, exit))?;
    let mut sink = ReportSink {
        out: &mut *out,
        err: &mut *err,
        output: invocation.output,
        workspace,
        stdout_report: run.stdout_report,
    };
    let mut reports_ok = run.failure_reports_ok;
    match write_results_reports(
        &mut sink,
        run.results_reports,
        reported,
        complete_outcome,
        bazel_code,
        run.run_id,
    ) {
        Ok(landed) => reports_ok &= landed,
        Err(exit) => return Err(kept_child(err, bazel_code, exit)),
    }
    let account = (verb == WorkflowVerb::Coverage && detail.is_empty()).then(|| {
        account_coverage(
            sources,
            slice::from_ref(lcov),
            invocation,
            workspace,
            query_runner,
            whole_repo,
            targets,
        )
    });
    let sources_document = account
        .as_ref()
        .map(|account| sources_report(sources, account, invocation.coverage_minimums.min));
    let planned = PlannedRun {
        verb,
        suites,
        lcov,
        detail,
        sources_document: sources_document.as_deref(),
        complete: complete_outcome,
    };
    match write_planned_reports(&mut sink, run.planned_reports, &planned, reports_ok) {
        Ok(ok) => reports_ok = ok,
        Err(exit) => return Err(kept_child(err, bazel_code, exit)),
    }
    if !*explained {
        announce_incomplete(invocation.output, out, err, detail)
            .map_err(|exit| kept_child(err, bazel_code, exit))?;
    }
    announce_empty_coverage(invocation.output, out, err, *empty_coverage)
        .map_err(|exit| kept_child(err, bazel_code, exit))?;
    let strict = dx_output::meets_threshold(Severity::Warning, invocation.fail_on);
    let collector_ok = announce_no_collector(invocation.output, out, err, no_collector, strict)
        .map_err(|exit| kept_child(err, bazel_code, exit))?;
    let inputs = CoverageInputs {
        invocation,
        verb,
        workspace,
        query_runner,
        account: account.as_ref(),
        sources,
        lcov: slice::from_ref(lcov),
    };
    let (threshold_ok, sources_ok, changed_ok) =
        coverage_gates(&inputs, out, err).map_err(|exit| kept_child(err, bazel_code, exit))?;
    Ok(Emitted {
        counts,
        reports_ok,
        gates_ok: threshold_ok && collector_ok && sources_ok && changed_ok,
    })
}

fn finish(
    ctx: &Ctx<'_>,
    run: &RunInputs<'_>,
    gathered: &Gathered,
    emitted: &Emitted,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Ctx {
        invocation,
        bazel_code,
        ..
    } = *ctx;
    let reported = &gathered.reported;
    let counts = &emitted.counts;
    let next = if bazel_code == BAZEL_TESTS_FAILED {
        failure_next(ctx.workspace, reported).unwrap_or_else(|error| {
            dx_output::write_stderr(err, format_args!("dx: {error}\n"));
            None
        })
    } else {
        None
    };
    let code = if bazel_code != 0i32 {
        bazel_code
    } else {
        i32::from(!(gathered.complete && emitted.reports_ok && emitted.gates_ok))
    };
    let no_tests = if gathered.all_filtered {
        Some("a test filter removed every test")
    } else if bazel_code == BAZEL_NO_TESTS && reported.is_empty() {
        Some("no test targets match the scope")
    } else {
        None
    };
    if let Some(message) = no_tests {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {message}\n", ErrorCode::NoTests.name()),
        );
        report_next(err, ErrorCode::NoTests);
    } else if invocation.output != OutputMode::Json
        && bazel_code != 0i32
        && !(bazel_code == BAZEL_TESTS_FAILED && counts.failed > 0)
    {
        report_bazel_next(err, bazel_code);
    } else if invocation.output != OutputMode::Json && bazel_code == BAZEL_TESTS_FAILED {
        if let Some(next) = &next {
            dx_output::write_stderr(err, format_args!("next: {next}\n"));
        } else {
            report_next(err, ErrorCode::TestsFailed);
        }
    }
    if invocation.output == OutputMode::Json {
        if let Err(exit) = emit_exit_events(out, invocation, bazel_code, counts, next, no_tests) {
            return kept_child(err, bazel_code, exit);
        }
        let finished = command_finished(
            code,
            &FinishedCounts {
                results_complete: Some(gathered.complete && emitted.reports_ok),
                run_id: (!run.results_reports.is_empty()).then(|| run.run_id.to_owned()),
                tests: (!reported.is_empty()).then_some(*counts),
                actions: run.actions.clone(),
                ..FinishedCounts::default()
            },
        );
        if let Err(exit) = emit_event(out, &finished) {
            return kept_child(err, bazel_code, exit);
        }
    }
    code
}

fn failure_phase(
    ctx: &Ctx<'_>,
    failure_reports: &[PlannedReport],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(usize, bool), i32> {
    let Ctx {
        invocation,
        workspace,
        bep,
        bazel_code,
        joined,
        ..
    } = *ctx;
    let elsewhere = joined.is_some() && matches!(bazel_code, BAZEL_TESTS_FAILED | BAZEL_NO_TESTS);
    let unjoined = Foreign::default();
    let foreign = joined.unwrap_or(&unjoined);
    let failure_count = if bazel_code != 0i32 && !elsewhere {
        match report_own_build_failures(bep, foreign, invocation.output, out, err) {
            Ok(reported) => reported.count,
            Err(exit) => return Err(kept_child(err, bazel_code, exit)),
        }
    } else {
        0
    };
    match write_failure_reports(
        invocation,
        workspace,
        bep,
        bazel_code,
        failure_reports,
        out,
        err,
    ) {
        Ok(landed) => Ok((failure_count, landed)),
        Err(exit) => Err(kept_child(err, bazel_code, exit)),
    }
}

fn write_results_reports(
    sink: &mut ReportSink<'_>,
    results_reports: &[PlannedReport],
    reported: &[TestOutcome],
    complete: bool,
    bazel_code: i32,
    run_id: &str,
) -> Result<bool, i32> {
    let mut landed_all = true;
    if !results_reports.is_empty() {
        let document = match results_document(reported, complete, bazel_code, run_id) {
            Ok(document) => document,
            Err(error) => {
                sink.failed(
                    &format!("cannot build the results report: {error}"),
                    REPORT_BUG_NEXT,
                )?;
                return Ok(false);
            }
        };
        for planned in results_reports {
            landed_all &= sink.write("results", &planned.destination, &document, complete)?;
        }
    }
    Ok(landed_all)
}

fn account_coverage(
    sources: &mut Sources,
    lcov: &[String],
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    whole_repo: bool,
    targets: &[String],
) -> CellAccount {
    let mut account = account_sources(sources, lcov, targets, workspace);
    sources.candidate = candidate(workspace, query_runner);
    if whole_repo {
        match tracked_orphans(workspace, query_runner, &invocation.bazel_startup_options) {
            Ok(orphans) => account.record_orphans(orphans),
            Err(Unavailable::NotGit) => {
                sources.tracked_unavailable =
                    Some("tracked sources unavailable: not a Git work tree".to_owned());
            }
            Err(Unavailable::Failed(why)) => account
                .errors
                .push(format!("tracked sources unavailable: {why}")),
        }
    }
    account
}

fn write_planned_reports(
    sink: &mut ReportSink<'_>,
    planned_reports: &[PlannedReport],
    run: &PlannedRun<'_>,
    mut reports_ok: bool,
) -> Result<bool, i32> {
    for planned in planned_reports {
        let name = planned.format.name();
        let document = match render_report(
            run.verb,
            run.suites,
            run.lcov,
            run.detail,
            planned.format,
            run.sources_document,
        ) {
            Ok(document) => document,
            Err(reason) => {
                reports_ok = false;
                let message = format!("failed to render {name} report: {reason}");
                let next = if !run.detail.is_empty() && reason.message() == run.detail {
                    EVIDENCE_GAP_NEXT
                } else {
                    REPORT_BUG_NEXT
                };
                sink.failed(&message, next)?;
                continue;
            }
        };
        let complete_so_far = run.complete && reports_ok;
        reports_ok &= sink.write(name, &planned.destination, &document, complete_so_far)?;
    }
    Ok(reports_ok)
}

fn coverage_gates(
    inputs: &CoverageInputs<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(bool, bool, bool), i32> {
    let CoverageInputs {
        invocation,
        verb,
        workspace,
        query_runner,
        account,
        sources,
        lcov,
    } = *inputs;
    let coverage = verb == WorkflowVerb::Coverage;
    let enforced = invocation
        .coverage_minimums
        .min
        .filter(|_| !invocation.no_coverage_min);
    let threshold_ok = if coverage {
        coverage_threshold(enforced, account, sources, invocation.output, out, err)?
    } else {
        true
    };
    if coverage && let Some(account) = account {
        coverage_summary(account, enforced.is_none(), invocation.output, err);
    }
    let sources_ok = match account {
        Some(account) => {
            let enforce = enforced.is_some();
            coverage_sources(sources, account, invocation.output, enforce, out, err)? || !enforce
        }
        None => true,
    };
    if let Some(account) = account {
        coverage_event(
            sources,
            account,
            invocation.coverage_minimums.min,
            invocation.output,
            out,
        )?;
    }
    let changed_ok = if coverage {
        let gate = ChangedGate {
            minimum: invocation.coverage_minimums.min_changed_lines,
            account,
            invalid: &sources.invalid,
            lcov,
            workspace,
            runner: query_runner,
            output: invocation.output,
        };
        changed_coverage::changed_line_threshold(&gate, out, err)?
    } else {
        true
    };
    Ok((threshold_ok, sources_ok, changed_ok))
}

const PYTHON_WARNING_NEXT: &str = "fix the failed tests listed above and run the command again. A Python warning fails a test: to allow it, add it to `filterwarnings` under `[tool.pytest.ini_options]` in pyproject.toml and run `dx generate --apply`, or set `interpreter_options`, such as `[\"-Wdefault::DeprecationWarning\"]`, on the test target in its BUILD file.";

fn failed_on_python_warning(reported: &[TestOutcome]) -> bool {
    reported
        .iter()
        .filter(|outcome| !outcome.superseded)
        .filter_map(|outcome| outcome.log_tail.as_deref())
        .any(|log| log.contains(".py") && log.lines().any(raises_warning))
}

const JVM_ENDINGS: [&str; 3] = ["java", "kt", "scala"];

fn failure_next(workspace: &Path, reported: &[TestOutcome]) -> Result<Option<String>, String> {
    if failed_on_python_warning(reported) {
        return Ok(Some(PYTHON_WARNING_NEXT.to_owned()));
    }
    if let Some(next) = missing_data::missing_data(workspace, reported)? {
        return Ok(Some(next));
    }
    Ok(source_tree_reader(workspace, reported)?.map(|(file, target)| {
        format!(
            "fix the failed tests listed above and run the command again. `{file}` reads `src/main` or `src/test` by relative path, and a test sees only the files its target declares: add the ones it reads to `data` on {target} (`glob` stops at a package boundary, so each package under the directory needs its own `filegroup`), or read them from the classpath."
        )
    }))
}

fn source_tree_reader<'outcome>(
    workspace: &Path,
    reported: &'outcome [TestOutcome],
) -> Result<Option<(String, &'outcome str)>, String> {
    for outcome in reported.iter().filter(|outcome| !outcome.superseded) {
        let Some((package, _)) = outcome
            .target
            .trim_start_matches('@')
            .strip_prefix("//")
            .and_then(|label| label.split_once(':'))
        else {
            continue;
        };
        let failing = outcome
            .cases
            .iter()
            .filter(|case| matches!(case.outcome.as_str(), "failed" | "error"));
        for classname in failing.filter_map(|case| case.classname.as_deref()) {
            let qualified = classname.split('$').next().unwrap_or(classname);
            let class = qualified.rsplit('.').next().unwrap_or(qualified);
            for ending in JVM_ENDINGS {
                let file = Path::new(package).join(format!("{class}.{ending}"));
                let text = match std::fs::read(workspace.join(&file)) {
                    Ok(text) => text,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => {
                        return Err(format!("could not read {}: {error}", file.display()));
                    }
                };
                let text = String::from_utf8_lossy(&text);
                if text.contains("\"src/main") || text.contains("\"src/test") {
                    let slashed = if package.is_empty() {
                        format!("{class}.{ending}")
                    } else {
                        format!("{package}/{class}.{ending}")
                    };
                    return Ok(Some((slashed, outcome.target.as_str())));
                }
            }
        }
    }
    Ok(None)
}

fn raises_warning(line: &str) -> bool {
    let raised = ["E ", "INTERNALERROR> "]
        .iter()
        .find_map(|prefix| line.strip_prefix(prefix))
        .unwrap_or(line)
        .trim_start();
    let Some((name, _)) = raised.split_once(": ") else {
        return false;
    };
    let class = name.rsplit('.').next().unwrap_or(name);
    class.ends_with("Warning")
        && class != "Warning"
        && class.starts_with(|first: char| first.is_ascii_uppercase())
        && name
            .chars()
            .all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '.')
}

fn emit_exit_events(
    out: &mut dyn Write,
    invocation: &Invocation,
    bazel_code: i32,
    counts: &TestCounts,
    next: Option<String>,
    no_tests: Option<&str>,
) -> Result<(), i32> {
    if bazel_code == BAZEL_TESTS_FAILED && counts.failed > 0 {
        let message = format!(
            "{} failed; read the test_outcome events",
            counted(counts.failed, "test", "tests")
        );
        let mut event = bazel_exit_event(ErrorCode::TestsFailed, &message, bazel_code, "execute");
        if let Ok(event) = &mut event
            && let Some(next) = next
        {
            event["next"] = next.into();
        }
        emit_built(out, event)
    } else if let Some(message) = no_tests {
        emit_built(
            out,
            bazel_exit_event(ErrorCode::NoTests, message, bazel_code, "execute"),
        )
    } else if bazel_code != 0 {
        emit_built(
            out,
            bazel_exit_event(
                bazel_failure_code(bazel_code),
                &format!(
                    "Bazel {} failed with exit {bazel_code} (see stderr diagnostics)",
                    invocation.command.name(),
                ),
                bazel_code,
                "execute",
            ),
        )
    } else {
        Ok(())
    }
}

fn finish_without_tests(
    ctx: &Ctx<'_>,
    run: &RunInputs<'_>,
    results_complete: &mut bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Ctx {
        invocation,
        workspace,
        verb,
        bazel_code,
        ..
    } = *ctx;
    let mut sink = ReportSink {
        out: &mut *out,
        err: &mut *err,
        output: invocation.output,
        workspace,
        stdout_report: run.stdout_report,
    };
    let empty = PlannedRun {
        verb,
        suites: &[],
        lcov: "",
        detail: "",
        sources_document: None,
        complete: true,
    };
    let written = write_results_reports(
        &mut sink,
        run.results_reports,
        &[],
        true,
        bazel_code,
        run.run_id,
    )
    .and_then(|landed| write_planned_reports(&mut sink, run.planned_reports, &empty, landed));
    let landed = match written {
        Ok(landed) => landed && run.failure_reports_ok,
        Err(exit) => return kept_child(err, bazel_code, exit),
    };
    *results_complete = landed;
    no_tests_in_workspace(ctx, run, landed, out, err)
}

fn no_tests_in_workspace(
    ctx: &Ctx<'_>,
    run: &RunInputs<'_>,
    landed: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let output = ctx.invocation.output;
    let code = i32::from(!landed);
    let message = "the workspace has no test targets";
    match output {
        OutputMode::Json => {
            if let Err(exit) = emit_built(
                out,
                notice_event(&NoticeEvent::info(
                    NoticeCode::WorkspaceWithoutTests,
                    message,
                )),
            ) {
                return exit;
            }
            let finished = command_finished(
                code,
                &FinishedCounts {
                    results_complete: Some(landed),
                    run_id: (!run.results_reports.is_empty()).then(|| run.run_id.to_owned()),
                    actions: run.actions.clone(),
                    ..FinishedCounts::default()
                },
            );
            if let Err(exit) = emit_event(out, &finished) {
                return exit;
            }
        }
        OutputMode::Text { .. } => {
            dx_output::write_stderr(err, format_args!("dx: {message}\n"));
        }
        OutputMode::Diff => {}
    }
    code
}
