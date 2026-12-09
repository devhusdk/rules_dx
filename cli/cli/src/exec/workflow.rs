#[cfg(test)]
#[cfg(unix)]
#[path = "build_failure_launcher_tests.rs"]
mod build_failure_launcher_tests;
#[cfg(test)]
#[cfg(unix)]
#[path = "build_slots_launcher_tests.rs"]
mod build_slots_launcher_tests;
#[cfg(test)]
#[cfg(unix)]
#[path = "error_boundary_launcher_tests.rs"]
mod error_boundary_launcher_tests;
#[cfg(test)]
#[cfg(unix)]
#[path = "stream_probe_tests.rs"]
mod stream_probe_tests;
#[cfg(test)]
#[cfg(unix)]
#[path = "test_case_launcher_tests.rs"]
mod test_case_launcher_tests;
#[cfg(test)]
#[path = "workflow_delivery_tests.rs"]
mod workflow_delivery_tests;
use super::profile_report;
use super::run::execute_run;
use crate::exec::test_filter;
use crate::startup;
use dx_error::DxError;
use dx_exec_core::common::ActionTally;
use dx_exec_core::common::{
    CODE_UNREADABLE_BEP, Env, bazel_failure_code, check_stdout_write, emit_bazel_exit, emit_built,
    emit_event, emit_started, flush_out, kept_child, operational, pre_exec, read_actions,
    report_dx_error, resolve_failed, run_bazel, run_bazel_watched, warn_scope_excluded,
};
use dx_exec_deploy::execute_deploy;
use dx_exec_reports::build_failures::report_build_failures;
use dx_exec_reports::failure_reports::write_failure_reports;
use dx_exec_reports::skipped_targets::{group_skipped, read_skipped, skipped_notice};
use dx_exec_test_reports::{LiveTests, Streamed, TestReportsRequest, execute_test_reports};
use dx_output::{
    ActionCounts, FinishedCounts, NoticeEvent, OutputMode, command_finished, notice_event,
};
use dx_path::state;
use dx_plan::args::{Command, Invocation};
use dx_plan::plan::BuildPlan;
use dx_plan::plan::{WorkflowVerb, bep_path, plan_workflow, results_path, run_id};
use dx_plan::reports::{Destination, PlannedReport, StandardFormat, plan_reports};
use dx_plan::resolve::QueryRunner;
use dx_plan::resolve::ResolvedScope;
use dx_plan::resolve::{
    ResolveError, SelectionContext, exclude_test_support, resolve, resolve_for_test_with_selection,
};

use std::fs;

use std::fs::File;

use std::io::BufReader;

use std::io::Write;

use std::path::Path;

use std::time::Instant;

struct Launch<'a> {
    argv: &'a [String],
    bep: &'a Path,
    query_runner: &'a dyn QueryRunner,
    reports: &'a ReportSet,
    run_id: &'a str,
    runner: &'a dyn dx_process::Runner,
    tally: &'a ActionTally,
    trace: Option<&'a str>,
    verb: WorkflowVerb,
    whole_repo: bool,
    workspace: &'a Path,
}

struct ReportSet {
    failure: Vec<PlannedReport>,
    planned: Vec<PlannedReport>,
    results: Vec<PlannedReport>,
    stdout: bool,
}

struct OptionScope<'a> {
    query_runner: &'a dyn QueryRunner,
    resolved: &'a ResolvedScope,
    run_id: &'a str,
    selection: Option<&'a SelectionContext>,
    verb: WorkflowVerb,
    workspace: &'a Path,
}

struct BuildTail<'a> {
    actions: Option<ActionCounts>,
    bazel_code: i32,
    bep: &'a Path,
    failure_reports: &'a [PlannedReport],
    query_runner: &'a dyn QueryRunner,
    workspace: &'a Path,
}

pub(crate) fn execute_workflow(invocation: &Invocation, env: Env<'_>) -> i32 {
    run_workflow(invocation, env, &mut false, &mut false)
}

pub(crate) fn execute_workflow_phase(invocation: &Invocation, env: Env<'_>) -> (i32, bool, bool) {
    let mut complete = false;
    let mut host = false;
    let code = run_workflow(invocation, env, &mut complete, &mut host);
    (code, complete, host)
}

fn run_workflow(
    invocation: &Invocation,
    env: Env<'_>,
    complete: &mut bool,
    host: &mut bool,
) -> i32 {
    if invocation.command == Command::Run {
        return execute_run(invocation, env);
    }
    if invocation.command == Command::Deploy {
        return execute_deploy(invocation, env);
    }
    if invocation.command == Command::Coverage {
        return match with_coverage_minimums(invocation, env.workspace) {
            Ok(configured) => execute_checked(&configured, env, complete, host),
            Err(error) => resolve_failed(invocation.output, env.out, env.err, &error),
        };
    }
    execute_checked(invocation, env, complete, host)
}

fn with_coverage_minimums(
    invocation: &Invocation,
    workspace: &Path,
) -> Result<Invocation, ResolveError> {
    if invocation
        .affected_handoff
        .as_ref()
        .is_some_and(|handoff| handoff.whole_repo_tests)
    {
        return Ok(invocation.clone());
    }
    let coverage = dx_config::load(workspace)
        .map_err(|problem| ResolveError::Config {
            message: problem.to_string(),
        })?
        .map(|config| config.coverage)
        .unwrap_or_default();
    let mut configured = invocation.clone();
    configured.coverage_minimums = coverage;
    Ok(configured)
}

fn execute_checked(
    invocation: &Invocation,
    env: Env<'_>,
    complete: &mut bool,
    host: &mut bool,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        pid,
        nonce,
        out,
        err,
        actions,
        ci: _ci,
        audit_today: _audit_today,
        proc_root: _proc_root,
        edit_commit_json: _edit_commit_json,
    } = env;
    let run_id = run_id(pid, nonce, temp_dir);
    let reports = match plan_report_set(invocation, workspace) {
        Ok(reports) => reports,
        Err(message) => return pre_exec(invocation.output, out, err, &message),
    };
    let selection = selection_context(invocation);
    let resolved = match resolve_scope(
        invocation,
        selection.as_ref(),
        workspace,
        query_runner,
        out,
        err,
    ) {
        Ok(resolved) => resolved,
        Err(exit) => return exit,
    };
    let Some(base_verb) = invocation.command.workflow_verb() else {
        return pre_exec(
            invocation.output,
            out,
            err,
            &dx_process::unsupported_command(invocation.command.name()).to_string(),
        );
    };
    let verb = match (base_verb, &invocation.vendor) {
        (WorkflowVerb::Fetch, &Some(_)) => WorkflowVerb::Vendor,
        (other, _) => other,
    };
    let bep = bep_path(temp_dir, pid, nonce);
    let Some(bep_text) = bep.to_str().map(str::to_owned) else {
        return operational(
            invocation,
            out,
            err,
            CODE_UNREADABLE_BEP,
            &startup::temp_path_not_utf8(),
        );
    };
    let scope = OptionScope {
        query_runner,
        resolved: &resolved,
        run_id: &run_id,
        selection: selection.as_ref(),
        verb,
        workspace,
    };
    let (bazel_options, trace) = match workflow_options(invocation, &scope, out, err) {
        Ok(parts) => parts,
        Err(exit) => return exit,
    };
    let plan = match plan_for(invocation, verb, &resolved, &bazel_options, &bep_text) {
        Ok(plan) => plan,
        Err(error) => return pre_exec(invocation.output, out, err, &error.to_string()),
    };
    if let Err(exit) = announce_plan(invocation, out, reports.stdout, &plan.summary) {
        return exit;
    }
    if let Err(exit) = warn_scope_excluded(invocation.output, out, err, &resolved.kept) {
        return exit;
    }
    let launch = Launch {
        argv: &plan.argv,
        bep: &bep,
        query_runner,
        reports: &reports,
        run_id: &run_id,
        runner,
        tally: actions,
        trace: trace.as_deref(),
        verb,
        whole_repo: resolved.targets == ["//..."],
        workspace,
    };
    launch_plan(invocation, &launch, out, err, complete, host)
}

fn launch_plan(
    invocation: &Invocation,
    launch: &Launch<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    complete: &mut bool,
    host: &mut bool,
) -> i32 {
    let Launch {
        workspace,
        runner,
        query_runner,
        tally,
        verb,
        bep,
        trace,
        reports,
        run_id,
        whole_repo,
        argv,
    } = *launch;
    let mut streamed = Streamed::default();
    let ran = if matches!(verb, WorkflowVerb::Test | WorkflowVerb::Coverage) {
        let now = Instant::now();
        let mut live = LiveTests::new(workspace, bep, verb, invocation.output, now);
        let ran = run_bazel_watched(
            invocation,
            out,
            err,
            workspace,
            runner,
            argv,
            &mut |stdout, stderr| {
                live.poll(
                    stdout,
                    stderr,
                    Instant::now(),
                    dx_process_core::interrupted().is_some(),
                );
            },
        );
        streamed = live.streamed();
        ran
    } else {
        run_bazel(invocation, out, err, workspace, runner, argv, &[])
    };
    let bazel_code = match ran {
        Ok(code) => code,
        Err(exit) => {
            super::remove_scratch(bep);
            *host = true;
            return exit;
        }
    };
    let action_counts = read_actions(bep, tally);
    if let Some(profile) = trace
        && let Err(exit) = announce_profile(
            invocation,
            workspace,
            out,
            err,
            profile,
            Some(bep),
            action_counts.clone(),
        )
    {
        super::remove_scratch(bep);
        return kept_child(err, bazel_code, exit);
    }
    if matches!(
        verb,
        WorkflowVerb::Build | WorkflowVerb::Fetch | WorkflowVerb::Vendor
    ) {
        let tail = BuildTail {
            actions: action_counts,
            bazel_code,
            bep,
            failure_reports: &reports.failure,
            query_runner,
            workspace,
        };
        return finish_build(invocation, out, err, tail);
    }
    execute_test_reports(TestReportsRequest {
        actions: action_counts,
        bazel_code,
        bep,
        err,
        failure_reports: &reports.failure,
        invocation,
        out,
        planned_reports: &reports.planned,
        query_runner,
        results_complete: complete,
        results_reports: &reports.results,
        run_id,
        stdout_report: reports.stdout,
        streamed: &streamed,
        verb,
        whole_repo,
        workspace,
    })
}

fn plan_report_set(invocation: &Invocation, workspace: &Path) -> Result<ReportSet, String> {
    let results_default = invocation.output == OutputMode::Json
        && !matches!(invocation.command, Command::Build | Command::Fetch)
        && !invocation
            .reports
            .iter()
            .any(|report| StandardFormat::parse(&report.format) == Some(StandardFormat::Results));
    if results_default {
        super::remove_scratch(&results_path(workspace));
    }
    let all_reports = match plan_reports(
        workspace,
        invocation.command,
        &invocation.reports,
        &invocation.output,
    ) {
        Ok(planned) => planned,
        Err(error) => return Err(error.to_string()),
    };
    let (failure_reports, rest_reports): (Vec<_>, Vec<_>) = all_reports
        .into_iter()
        .partition(|report| report.format == StandardFormat::Failures);
    let (mut results_reports, planned_reports): (Vec<_>, Vec<_>) = rest_reports
        .into_iter()
        .partition(|report| report.format == StandardFormat::Results);
    let stdout_report = planned_reports
        .iter()
        .chain(failure_reports.iter())
        .chain(results_reports.iter())
        .any(|report| report.destination == Destination::Stdout);
    if results_default {
        let path = results_path(workspace);
        let local = state::local_dir(workspace);
        if let Err(error) = fs::create_dir_all(&local) {
            tracing::info!(%error, path = %local.display(), "cannot create the local state dir");
        }
        results_reports.push(PlannedReport {
            destination: Destination::File(path.to_string_lossy().into_owned()),
            format: StandardFormat::Results,
            path: Some(path),
        });
    }
    Ok(ReportSet {
        failure: failure_reports,
        planned: planned_reports,
        results: results_reports,
        stdout: stdout_report,
    })
}

fn announce_plan(
    invocation: &Invocation,
    out: &mut dyn Write,
    stdout_report: bool,
    summary: &str,
) -> Result<(), i32> {
    if invocation.output == OutputMode::Json {
        emit_started(invocation, out)
    } else if invocation.chatty() && !stdout_report {
        check_stdout_write(writeln!(out, "{summary}"))
    } else {
        Ok(())
    }
}

fn plan_for(
    invocation: &Invocation,
    verb: WorkflowVerb,
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_text: &str,
) -> Result<BuildPlan, DxError> {
    let build_mode = if verb == WorkflowVerb::Coverage {
        None
    } else {
        Some(invocation.build_mode())
    };
    let mut options = bazel_options.to_vec();
    if let Some(dir) = invocation
        .vendor
        .as_deref()
        .filter(|_| verb == WorkflowVerb::Vendor)
    {
        options.push(format!("--vendor_dir={dir}"));
    }
    plan_workflow(
        verb,
        resolved,
        &options,
        Some(bep_text),
        build_mode,
        &invocation.bazel_startup_options,
    )
}

fn workflow_options(
    invocation: &Invocation,
    scope: &OptionScope<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(Vec<String>, Option<String>), i32> {
    let OptionScope {
        verb,
        selection,
        resolved,
        workspace,
        query_runner,
        run_id,
    } = *scope;
    let mut bazel_options = invocation.quiet_bazel_options();
    if let Some(active) = selection.filter(|_| verb != WorkflowVerb::Build)
        && let Err(error) = test_filter::rust_filter_args(
            invocation.raw_bazel_options(),
            &resolved.targets,
            workspace,
            query_runner,
            active,
        )
        .map(|extra| bazel_options.extend(extra))
    {
        return Err(resolve_failed(invocation.output, out, err, &error));
    }
    let trace = start_profile(invocation, workspace, run_id, &mut bazel_options, out, err)?;
    Ok((bazel_options, trace))
}

fn selection_context(invocation: &Invocation) -> Option<SelectionContext> {
    match invocation.command {
        Command::Test => Some(SelectionContext::for_test_execution(
            invocation.build_mode(),
            invocation.raw_bazel_options(),
            &invocation.bazel_startup_options,
        )),
        Command::Coverage => Some(SelectionContext::unconfigured_with_options(
            invocation.raw_bazel_options(),
            &invocation.bazel_startup_options,
        )),
        Command::Security
        | Command::License
        | Command::Lint
        | Command::Typecheck
        | Command::Format
        | Command::Generate
        | Command::Build
        | Command::Bench
        | Command::Run
        | Command::Deploy
        | Command::Check
        | Command::Clean
        | Command::Lock
        | Command::Update
        | Command::Sync
        | Command::Init
        | Command::Upgrade
        | Command::Status
        | Command::Watch
        | Command::Completion
        | Command::Docs
        | Command::Worktree
        | Command::Fuzz
        | Command::Config
        | Command::Fetch => None,
    }
}

fn resolve_scope(
    invocation: &Invocation,
    selection: Option<&SelectionContext>,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<ResolvedScope, i32> {
    let resolved = match (invocation.command, selection) {
        (Command::Build | Command::Fetch, _) => resolve(
            &invocation.targets,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
        ),
        (Command::Test | Command::Coverage, Some(active)) => resolve_for_test_with_selection(
            &invocation.targets,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
            active,
        )
        .and_then(|resolved| exclude_test_support(resolved, workspace, query_runner, active)),
        _ => {
            return Err(pre_exec(
                invocation.output,
                out,
                err,
                &dx_process::unsupported_command(invocation.command.name()).to_string(),
            ));
        }
    };
    resolved.map_err(|error| resolve_failed(invocation.output, out, err, &error))
}

fn start_profile(
    invocation: &Invocation,
    workspace: &Path,
    run_id: &str,
    bazel_options: &mut Vec<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Option<String>, i32> {
    if !invocation.timings {
        return Ok(None);
    }
    match prepare_trace(workspace, run_id) {
        Ok(path) => {
            bazel_options.push(format!("--profile={path}"));
            bazel_options.push("--experimental_collect_local_sandbox_action_metrics".to_owned());
            Ok(Some(path))
        }
        Err(error) => Err(report_dx_error(
            invocation.output,
            out,
            err,
            profile_report::CODE_PROFILE_UNREADABLE,
            &error,
        )),
    }
}

fn finish_build(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tail: BuildTail<'_>,
) -> i32 {
    let BuildTail {
        workspace,
        query_runner,
        bep,
        bazel_code,
        actions,
        failure_reports,
    } = tail;
    if bazel_code != 0i32
        && let Err(exit) = report_build_failures(bep, invocation.output, out, err)
    {
        super::remove_scratch(bep);
        return kept_child(err, bazel_code, exit);
    }
    let groups = group_skipped(&read_skipped(bep), invocation, workspace, query_runner);
    if let Err(exit) = skipped_notice(invocation.output, out, err, &groups) {
        super::remove_scratch(bep);
        return kept_child(err, bazel_code, exit);
    }
    let reports = write_failure_reports(
        invocation,
        workspace,
        bep,
        bazel_code,
        failure_reports,
        out,
        err,
    );
    super::remove_scratch(bep);
    let reports_ok = match reports {
        Ok(landed) => landed,
        Err(exit) => return kept_child(err, bazel_code, exit),
    };
    let code = if bazel_code == 0i32 && !reports_ok {
        1i32
    } else {
        bazel_code
    };
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_build_completion(invocation, out, bazel_code, code, actions)
    {
        return kept_child(err, code, exit);
    }
    code
}

pub(super) fn prepare_trace(workspace: &Path, run_id: &str) -> Result<String, DxError> {
    let dir = profile_report::dir(workspace);
    fs::create_dir_all(&dir).map_err(|error| {
        DxError::from_io(
            format!("could not create {}: {error}", dir.display()),
            &error,
        )
    })?;
    profile_report::prune(workspace);
    profile_report::profile_path(workspace, run_id)
        .to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| DxError::failure("profile path is not UTF-8"))
}

pub(super) fn announce_profile(
    invocation: &Invocation,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
    trace: &str,
    bep: Option<&Path>,
    counts: Option<ActionCounts>,
) -> Result<(), i32> {
    let cache = counts.map(|count| profile_report::CacheUse {
        executed: count.executed,
        disk: count.disk,
        remote: count.remote,
        local: count.local,
    });
    let bytes = bep
        .and_then(open_bep)
        .and_then(|file| dx_bep::collect_bytes_received(BufReader::new(file)));
    let totals = bep
        .and_then(open_bep)
        .and_then(|file| dx_bep::collect_build_totals(BufReader::new(file)));
    let parsed = profile_report::read_trace(Path::new(trace))
        .map_err(|error| error.to_string())
        .and_then(|text| {
            profile_report::build(&text, cache, bytes).map_err(|error| error.to_string())
        })
        .map(|report| profile_report::Report { totals, ..report });
    let report = match parsed {
        Ok(report) => report,
        Err(error) => {
            let message = format!("could not read the build profile {trace}: {error}");
            if invocation.output == OutputMode::Json {
                let notice = NoticeEvent {
                    related_command: Some(invocation.command.name().to_owned()),
                    path: Some(trace.to_owned()),
                    ..NoticeEvent::warning(profile_report::CODE_PROFILE_UNREADABLE, message)
                };
                return emit_built(out, notice_event(&notice));
            }
            if invocation.chatty() {
                dx_output::write_stderr(err, format_args!("dx: {message}\n"));
            }
            return Ok(());
        }
    };
    let report_file = profile_report::report_path(workspace);
    let value = report.json();
    if let Err(error) = dx_atomic_fs::write_atomic(&report_file, format!("{value}\n").as_bytes()) {
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: warning: could not write {}: {error}\n",
                report_file.display()
            ),
        );
    }
    if invocation.output == OutputMode::Json {
        let notice = NoticeEvent {
            related_command: Some(invocation.command.name().to_owned()),
            path: Some(report_file.display().to_string()),
            ..NoticeEvent::info(profile_report::CODE_PROFILE_REPORT, value.to_string())
        };
        return emit_built(out, notice_event(&notice));
    }
    if invocation.chatty() {
        dx_output::write_stderr(err, format_args!("{}\n", report.text()));
    }
    Ok(())
}

fn open_bep(bep: &Path) -> Option<File> {
    match File::open(bep) {
        Ok(file) => Some(file),
        Err(error) => {
            tracing::info!(%error, path = %bep.display(), "cannot open the build event file");
            None
        }
    }
}

fn emit_build_completion(
    invocation: &Invocation,
    out: &mut dyn Write,
    bazel_code: i32,
    code: i32,
    actions: Option<ActionCounts>,
) -> Result<(), i32> {
    if bazel_code != 0i32 {
        emit_bazel_exit(
            out,
            bazel_failure_code(bazel_code),
            &format!(
                "Bazel {} failed with exit {bazel_code} (see stderr diagnostics; run `dx status` for toolchain/pin)",
                invocation.command.name(),
            ),
            bazel_code,
        )?;
    }
    let counts = FinishedCounts {
        actions,
        ..FinishedCounts::default()
    };
    emit_event(out, &command_finished(code, &counts))?;
    flush_out(out)
}

#[cfg(test)]
mod tests {
    use super::super::print_actions;
    use super::super::test_support::{
        Harness, build_metrics_line, finished_actions, graph_rule, graph_rule_of_kind, invocation,
        test_result_full_line, test_result_line, write_bep_artifact,
    };
    use core::fmt::Write as _;
    use dx_config::CoverageConfig;
    use dx_output::OutputMode;
    use dx_plan::args;
    use dx_plan::args::AGENT_QUIET_FLAGS;
    use dx_plan::args::AffectedHandoff;
    use dx_plan::plan;
    use dx_testing::cli;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::fs;
    use std::io::Write;
    use std::process;

    #[test]
    fn fetch_runs_one_bazel_fetch_and_keeps_its_exit_code() {
        for code in [0i32, 37i32] {
            let harness = Harness::new("fetch-exit");
            let run = harness.probe_with(&invocation(&["fetch"]), &[Some(code)]);
            assert_eq!(run.code, code, "{run:?}");
            assert_eq!(run.argv.len(), 1, "{run:?}");
            assert!(run.argv[0].contains(&"fetch".to_owned()), "{run:?}");
        }
    }

    #[test]
    fn whole_repo_tests_coverage_checks_no_minimum() {
        let dir = tempfile::tempdir().expect("tempdir");
        dx_test_scratch::write(
            dir.path(),
            "dx.toml",
            "schema_version = 1\n\n[coverage]\nmin = 100\n",
        )
        .unwrap();
        let mut coverage = invocation(&["coverage", "//:smoke"]);
        let configured = super::with_coverage_minimums(&coverage, dir.path()).expect("config");
        assert_eq!(configured.coverage_minimums.min, Some(100));
        coverage.affected_handoff = Some(AffectedHandoff {
            whole_repo_tests: true,
            ..AffectedHandoff::default()
        });
        let exempt = super::with_coverage_minimums(&coverage, dir.path()).expect("config");
        assert_eq!(exempt.coverage_minimums, CoverageConfig::default());
    }

    #[test]
    fn workflow_phase_reports_test_completeness() {
        let harness = Harness::new("workflow-phase-build");
        let inv = args::apply_here(
            &invocation(&["build", "--output=text"]),
            &harness.workspace,
            &harness.cwd,
        )
        .expect("resolve workspace");
        let runner = harness.runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let phase = super::execute_workflow_phase(&inv, harness.env(&runner, &mut out, &mut err));
        assert_eq!(phase, (0i32, false, false));

        let fresh = Harness::new("workflow-phase-test");
        let uri = write_bep_artifact(
            &fresh,
            "test.xml",
            br#"<testsuites><testsuite name="s"><testcase name="passes" classname="c"/></testsuite></testsuites>"#,
        );
        let test_harness = Harness {
            raw_bep: Some(vec![test_result_line(
                "//a:t",
                &[(String::from("test.xml"), uri)],
            )]),
            ..fresh
        };
        let test_inv = args::apply_here(
            &invocation(&["test", "--output=text"]),
            &test_harness.workspace,
            &test_harness.cwd,
        )
        .expect("resolve workspace");
        let test_runner = test_harness.runner();
        let (mut test_out, mut test_err) = (Vec::new(), Vec::new());
        let test_phase = super::execute_workflow_phase(
            &test_inv,
            test_harness.env(&test_runner, &mut test_out, &mut test_err),
        );
        assert_eq!(test_phase, (0i32, true, false));
    }

    #[test]
    fn build_server_crash_reports_server_crashed() {
        let harness = Harness {
            bazel_code: 37,
            ..Harness::new("build-crash")
        };
        let (code, out, _) = harness.run(&["build", "--output=json"]);
        assert_eq!(code, 37i32, "{out}");
        assert!(out.contains("\"code\":\"server_crashed\""), "{out}");
        assert!(out.contains("\"cause\":\"host\""), "{out}");
        assert!(!out.contains("bazel_failed"), "{out}");
    }

    #[test]
    fn build_preserves_bazel_status_verbatim() {
        let harness = Harness::new("build-ok");
        let (code, out, _) = harness.run(&["build", "--output=text"]);
        assert_eq!(code, 0i32);
        assert!(out.contains("Running build for //..."), "{out}");
        let failing = Harness {
            bazel_code: 3,
            ..Harness::new("build-fails")
        };
        let (exit, _, _) = failing.run(&["build", "--output=text"]);
        assert_eq!(exit, 3i32);
    }

    #[test]
    fn agent_json_runs_pass_quiet_flags_before_the_callers_options() {
        let harness = Harness::new("agent-quiet");
        let mut inv = invocation(&["test", "--output=json", "--", "--jobs=2"]);
        inv.agent = true;
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        let argv = &run.argv[0];
        let quiet = argv
            .iter()
            .position(|arg| arg == "--noshow_progress")
            .expect("quiet flag");
        let jobs = argv.iter().position(|arg| arg == "--jobs=2").expect("jobs");
        assert!(quiet < jobs, "{argv:?}");
        for flag in AGENT_QUIET_FLAGS {
            assert!(argv.contains(&flag.to_owned()), "{flag}: {argv:?}");
        }
        let plain = Harness::new("agent-off");
        let json_inv = invocation(&["test", "--output=json"]);
        let json_run = plain.probe_with(&json_inv, &[Some(0i32)]);
        assert!(!json_run.argv[0].contains(&"--noshow_progress".to_owned()));
        let mut text_inv = invocation(&["test", "--output=text"]);
        text_inv.agent = true;
        let text_run = plain.probe_with(&text_inv, &[Some(0i32)]);
        assert!(!text_run.argv[0].contains(&"--noshow_progress".to_owned()));
    }

    #[test]
    fn agent_env_test_run_is_short_quiet_and_complete() {
        let env = |name: &str| (name == "CLAUDECODE").then(|| "1".to_owned());
        let inv = args::parse_with(&cli::strings(&["test", "//..."]), &env).expect("parse");
        let harness = Harness::new("agent-done");
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        for flag in AGENT_QUIET_FLAGS {
            assert!(
                run.argv[0].contains(&flag.to_owned()),
                "{flag}: {:?}",
                run.argv
            );
        }
        let ok_uri = write_bep_artifact(
            &harness,
            "ok.xml",
            br#"<testsuites><testsuite name="s"><testcase name="ok"/></testsuite></testsuites>"#,
        );
        let mut lines = Vec::new();
        for index in 0i32..200i32 {
            lines.push(test_result_line(
                &format!("//pkg:pass{index}"),
                &[(String::from("test.xml"), ok_uri.clone())],
            ));
        }
        let uri = write_bep_artifact(
            &harness,
            "fail.xml",
            br#"<testsuites><testsuite name="s"><testcase name="fails" classname="c"><failure message="boom">t</failure></testcase></testsuite></testsuites>"#,
        );
        lines.push(test_result_full_line(
            "//pkg:bad",
            1,
            1,
            1,
            "FAILED",
            None,
            None,
            None,
            &[(String::from("test.xml"), uri)],
        ));
        let failing = Harness {
            bazel_code: 3,
            raw_bep: Some(lines),
            ..harness
        };
        let (_, out, err) = failing.execute_with(&inv, &failing.runner());
        assert!(out.lines().count() < 30, "{out}");
        assert!(err.is_empty(), "{err}");
        assert!(out.contains("\"failing_cases\""), "{out}");
        assert!(out.contains("boom"), "{out}");
        assert!(failing.workspace.join(".dx/local/results.json").is_file());
    }

    #[test]
    fn profile_passes_the_trace_flag_and_reports_json_and_text() {
        let harness = Harness::new("build-profile");
        let dir = harness.workspace.join(".dx").join("local").join("timings");
        fs::create_dir_all(&dir).expect("dir");
        let id = plan::run_id(process::id(), 0, &harness.temp);
        let trace = dir.join(format!("{id}.json.gz"));
        let json =
            r#"{"traceEvents":[{"cat":"action processing","name":"slow","ts":0,"dur":2000000}]}"#;
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        Write::write_all(&mut gz, json.as_bytes()).expect("gzip");
        fs::write(&trace, gz.finish().expect("finish")).expect("trace");
        let inv = invocation(&["build", "--timings", "--output=json"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        let flag = format!("--profile={}", trace.display());
        assert!(run.argv[0].contains(&flag), "{:?}", run.argv);
        assert!(
            run.argv[0].contains(&"--experimental_collect_local_sandbox_action_metrics".to_owned()),
            "{:?}",
            run.argv
        );
        let notice = run
            .out
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("json"))
            .find(|event| event["code"] == "timings_report")
            .expect("notice");
        assert_eq!(
            notice["path"],
            dir.join("report.json").display().to_string()
        );
        assert!(
            notice["message"]
                .as_str()
                .expect("message")
                .contains("slow")
        );
        assert!(dir.join("report.json").is_file());
        let (code, _, err) = harness.run(&["build", "--timings"]);
        assert_eq!(code, 0i32);
        assert!(err.contains("dx: timings, wall time 2.0s"), "{err}");
        let untimed = harness.probe_with(&invocation(&["build"]), &[Some(0i32)]);
        assert!(
            !untimed.argv[0]
                .iter()
                .any(|arg| arg.starts_with("--profile"))
        );
    }

    #[test]
    fn profile_reports_json_and_text_from_the_trace() {
        let harness = Harness::new("build-profile-report");
        let dir = harness.workspace.join(".dx").join("local").join("timings");
        fs::create_dir_all(&dir).expect("dir");
        let trace = dir.join("1.json.gz");
        let json =
            r#"{"traceEvents":[{"cat":"action processing","name":"slow","ts":0,"dur":2000000}]}"#;
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        Write::write_all(&mut gz, json.as_bytes()).expect("gzip");
        fs::write(&trace, gz.finish().expect("finish")).expect("trace");
        let trace_text = trace.to_str().expect("utf8");
        let bep = harness.workspace.join("missing-bep.json");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let inv = invocation(&["build", "--timings", "--output=json"]);
        super::announce_profile(
            &inv,
            &harness.workspace,
            &mut out,
            &mut err,
            trace_text,
            Some(&bep),
            None,
        )
        .expect("announce");
        let notice: serde_json::Value = serde_json::from_slice(&out).expect("json");
        assert_eq!(notice["code"], "timings_report");
        assert_eq!(
            notice["path"],
            dir.join("report.json").display().to_string()
        );
        assert!(
            notice["message"]
                .as_str()
                .expect("message")
                .contains("slow")
        );
        assert!(dir.join("report.json").is_file());
        let mut timing_err = Vec::new();
        let timing_inv = invocation(&["build", "--timings"]);
        super::announce_profile(
            &timing_inv,
            &harness.workspace,
            &mut Vec::new(),
            &mut timing_err,
            trace_text,
            Some(&bep),
            None,
        )
        .expect("announce");
        let timing_text = String::from_utf8(timing_err).expect("utf8");
        assert!(
            timing_text.contains("dx: timings, wall time 2.0s"),
            "{timing_text}"
        );
    }

    #[test]
    fn a_users_execution_log_flag_reaches_bazel() {
        let harness = Harness::new("build-own-exec-log");
        let flag = "--execution_log_compact_file=/tmp/l";
        let inv = invocation(&["build", "--", flag]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{run:?}");
        assert!(run.argv[0].contains(&flag.to_owned()), "{:?}", run.argv);
        assert!(!harness.workspace.join(".dx/local/explain").exists());
    }

    #[test]
    fn build_mode_flags_reach_bazel_argv() {
        for (words, flag) in [
            (vec!["build"], "--config=dx_build_dev"),
            (vec!["build", "--debug"], "--config=dx_build_debug"),
            (vec!["build", "--release"], "--config=dx_build_release"),
        ] {
            let harness = Harness::new("build-profile");
            let inv = invocation(&words);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            assert_eq!(run.code, 0i32, "{words:?}");
            assert_eq!(run.argv.len(), 1, "{words:?}");
            assert!(
                run.argv[0].contains(&flag.to_owned()),
                "{words:?} argv missing {flag}: {:?}",
                run.argv
            );
        }
    }

    #[test]
    fn build_forwards_consumer_configs_and_rejects_conflicting_dx_build_mode() {
        let harness = Harness::new("build-consumer-config");
        let inv = invocation(&["build", "--", "--config=ci", "--config=sanitizer"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{run:?}");
        assert_eq!(run.argv.len(), 1, "{run:?}");
        let argv = &run.argv[0];
        let dev = argv
            .iter()
            .position(|arg| arg == "--config=dx_build_dev")
            .expect("profile reaches bazel");
        let ci = argv
            .iter()
            .position(|arg| arg == "--config=ci")
            .expect("consumer config reaches bazel");
        let sanitizer = argv
            .iter()
            .position(|arg| arg == "--config=sanitizer")
            .expect("consumer config reaches bazel");
        assert!(dev < ci && ci < sanitizer, "{argv:?}");
        let conflicting = Harness::new("build-conflicting-config");
        let (code, _, err) = conflicting.run(&["build", "--", "--config=dx_build_release"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("config"), "{err}");
    }

    fn queried_rules(rules: &[(&str, &str, Option<&str>, Option<bool>)]) -> String {
        rules
            .iter()
            .fold(String::new(), |mut out, &(name, class, upstream, harness)| {
                let mut attributes = Vec::new();
                if let Some(upstream_name) = upstream {
                    attributes.push(serde_json::json!({"name": "upstream", "stringValue": upstream_name}));
                }
                if let Some(libtest) = harness {
                    attributes
                        .push(serde_json::json!({"name": "use_libtest_harness", "booleanValue": libtest}));
                }
                let target = serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleClass": class, "attribute": attributes}});
                writeln!(out, "{target}").unwrap_or_default();
                out
            })
    }

    #[test]
    fn and_coverage_forward_test_binary_args_to_bazel() {
        for command in ["test", "coverage"] {
            let harness = Harness::new("wf-test-args");
            harness
                .query
                .script_stdout(&queried_rules(&[("//pkg:unit", "py_test", None, None)]));
            let inv = invocation(&[command, "--", "--test_arg=--exact", "--test_filter=unit"]);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            assert_eq!(run.argv.len(), 1, "{command}: {run:?}");
            let argv = &run.argv[0];
            let position = argv
                .iter()
                .position(|arg| arg == "--test_arg=--exact")
                .expect("test_arg reaches bazel");
            assert_eq!(
                &argv[position..position + 2],
                &[
                    "--test_arg=--exact".to_owned(),
                    "--test_filter=unit".to_owned()
                ],
                "{command}: {argv:?}"
            );
        }
    }

    #[test]
    fn args_with_spaces_and_unicode_reach_bazel_as_single_arguments() {
        let unicode = "--test_arg=--name=h\u{e9}llo w\u{f6}rld \u{65e5}\u{672c}";
        for command in ["test", "coverage"] {
            let harness = Harness::new("wf-test-args-verbatim");
            harness
                .query
                .script_stdout(&queried_rules(&[("//pkg:unit", "py_test", None, None)]));
            let inv = invocation(&[
                command,
                "--",
                unicode,
                "--test_arg=--sentinel",
                "--test_arg=--ignored",
            ]);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            assert_eq!(run.argv.len(), 1, "{command}: {run:?}");
            let argv = &run.argv[0];
            let position = argv
                .iter()
                .position(|arg| arg == unicode)
                .expect("the unicode test_arg reaches bazel");
            assert_eq!(
                &argv[position..position + 3],
                &[
                    unicode.to_owned(),
                    "--test_arg=--sentinel".to_owned(),
                    "--test_arg=--ignored".to_owned()
                ],
                "{command}: {argv:?}"
            );
            assert_eq!(
                argv.iter()
                    .filter(|arg| arg.starts_with("--test_arg"))
                    .count(),
                3,
                "{command}: {argv:?}"
            );
        }
    }

    #[test]
    fn filter_reaches_rust_test_binaries_as_a_libtest_filter() {
        for command in ["test", "coverage"] {
            let harness = Harness::new("wf-rust-filter");
            harness.query.script_stdout(&queried_rules(&[
                (
                    "//cli:dx_cli_test",
                    "_rust_forward_test",
                    Some("//cli:dx_cli_test_upstream"),
                    None,
                ),
                ("//cli:dx_cli_test_upstream", "rust_test", None, Some(true)),
                ("//cli:raw_test", "rust_test", None, None),
            ]));
            let inv = invocation(&[command, "--", "--test_filter=slots"]);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            let queries = harness.query.calls.borrow();
            assert_eq!(queries.len(), 1, "{command}: {queries:?}");
            assert!(harness.query.info_calls.borrow().is_empty(), "{command}");
            let query = &queries[0];
            assert!(query.contains(&"query".to_owned()), "{query:?}");
            assert!(
                query.contains(&"--output=streamed_jsonproto".to_owned()),
                "{query:?}"
            );
            assert_eq!(
                query.last().map(String::as_str),
                Some("tests(\"//...\") + labels(upstream, tests(\"//...\"))"),
                "{query:?}"
            );
            let argv = &run.argv[0];
            let filter = argv
                .iter()
                .position(|arg| arg == "--test_filter=slots")
                .expect("test_filter reaches bazel");
            let test_arg = argv
                .iter()
                .position(|arg| arg == "--test_arg=slots")
                .expect("filter reaches the rust test binary");
            assert!(filter < test_arg, "{command}: {argv:?}");
        }
    }

    #[test]
    fn filter_skips_the_libtest_filter_for_tests_without_the_harness() {
        for command in ["test", "coverage"] {
            let harness = Harness::new("wf-rust-no-harness");
            harness.query.script_stdout(&queried_rules(&[
                (
                    "//cli:raw_test",
                    "_rust_forward_test",
                    Some("//cli:raw_test_upstream"),
                    None,
                ),
                ("//cli:raw_test_upstream", "rust_test", None, Some(false)),
            ]));
            let inv = invocation(&[command, "--", "--test_filter=slots"]);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            assert_eq!(harness.query.calls.borrow().len(), 1, "{command}");
            let argv = &run.argv[0];
            assert!(
                !argv.iter().any(|arg| arg.starts_with("--test_arg")),
                "{command}: {argv:?}"
            );
            assert!(argv.contains(&"--test_filter=slots".to_owned()), "{argv:?}");
        }
    }

    #[test]
    fn filter_kind_query_failure_stops_before_bazel() {
        for command in ["test", "coverage"] {
            let harness = Harness::new("wf-rust-filter-fails");
            harness.query.script_failure(7, "ERROR: no such package\n");
            let inv = invocation(&[command, "--", "--test_filter=slots"]);
            let mut stderr_bytes = Vec::new();
            let run =
                harness.probe_streams(&inv, &[Some(0i32)], &mut Vec::new(), &mut stderr_bytes);
            let err = String::from_utf8(stderr_bytes).expect("stderr");
            assert_ne!(run.code, 0i32, "{command}: {err}");
            assert!(run.argv.is_empty(), "{command}: {run:?}");
            assert!(err.contains("query"), "{command}: {err}");
        }
    }

    #[test]
    fn filter_kind_query_forwards_only_repository_options() {
        for command in ["test", "coverage"] {
            let harness = Harness::new("wf-rust-filter-options");
            harness.query.script_stdout(&queried_rules(&[(
                "//cli:dx_cli_test",
                "_rust_forward_test",
                None,
                None,
            )]));
            let inv = invocation(&[
                command,
                "--",
                "--test_filter=slots",
                "--config=ci",
                "--override_repository=foo=/x",
                "--repo_env=K=V",
                "--test_tag_filters=unit",
                "--platforms=//:x",
            ]);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            let queries = harness.query.calls.borrow();
            assert_eq!(queries.len(), 1, "{command}: {queries:?}");
            for query in queries.iter() {
                for kept in ["--override_repository=foo=/x", "--repo_env=K=V"] {
                    assert!(query.contains(&kept.to_owned()), "{kept}: {query:?}");
                }
                for dropped in [
                    "--test_filter=slots",
                    "--test_tag_filters=unit",
                    "--platforms=//:x",
                    "--config=ci",
                ] {
                    assert!(!query.contains(&dropped.to_owned()), "{dropped}: {query:?}");
                }
                assert!(
                    !query.iter().any(|arg| arg.starts_with("--config=dx_")),
                    "{query:?}"
                );
            }
            let argv = &run.argv[0];
            assert!(argv.contains(&"--config=ci".to_owned()), "{argv:?}");
            assert!(argv.contains(&"--test_arg=slots".to_owned()), "{argv:?}");
        }
    }

    #[test]
    fn filter_with_a_conflicting_build_mode_still_exits_usage() {
        let harness = Harness::new("wf-rust-filter-conflict");
        let inv = invocation(&["test", "--", "--test_filter=x", "--config=dx_build_release"]);
        let mut stderr_bytes = Vec::new();
        let run = harness.probe_streams(&inv, &[Some(0i32)], &mut Vec::new(), &mut stderr_bytes);
        let err = String::from_utf8(stderr_bytes).expect("stderr");
        assert_eq!(run.code, 2i32, "{err}");
        assert!(run.argv.is_empty(), "{run:?}");
    }

    #[test]
    fn filter_stays_a_bazel_option_for_mixed_or_empty_selections() {
        for kinds in [
            queried_rules(&[
                ("//cli:unit", "_rust_forward_test", None, None),
                ("//py:unit", "py_test", None, None),
            ]),
            queried_rules(&[("//py:unit", "py_test", None, None)]),
            String::new(),
        ] {
            let harness = Harness::new("wf-mixed-filter");
            harness.query.script_stdout(&kinds);
            let inv = invocation(&["test", "--", "--test_filter", "unit"]);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            let argv = &run.argv[0];
            assert!(
                !argv.iter().any(|arg| arg.starts_with("--test_arg")),
                "{kinds:?}: {argv:?}"
            );
            assert!(argv.contains(&"--test_filter".to_owned()), "{argv:?}");
        }
        let harness = Harness::new("wf-no-filter");
        let inv = invocation(&["test", "--", "--jobs=2"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert!(harness.query.calls.borrow().is_empty());
        assert!(!run.argv[0].iter().any(|arg| arg.starts_with("--test_arg")));
    }

    #[test]
    fn build_still_rejects_test_binary_args() {
        let harness = Harness::new("wf-build-test-args");
        let (code, _, err) = harness.run(&["build", "--", "--test_arg=--exact"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("test_arg"), "{err}");
    }

    #[test]
    fn workflow_bad_report_is_pre_exec() {
        let harness = Harness::new("wf-bad-report");
        let (code, _, err) = harness.run(&["build", "--report=junit=a.xml"]);
        assert_eq!(code, 2i32, "{err}");
    }

    #[test]
    fn workflow_bad_scope_is_pre_exec() {
        let harness = Harness::new("wf-bad-scope");
        let (code, _, err) = harness.run(&["build", "nope.py"]);
        assert_eq!(code, 2i32, "{err}");
    }

    #[test]
    fn workflow_conflicting_option_is_pre_exec() {
        let harness = Harness::new("wf-conflict");
        let (code, _, err) = harness.run(&["build", "--", "--home_rc"]);
        assert_eq!(code, 2i32, "{err}");
    }

    #[test]
    #[cfg(unix)]
    fn workflow_non_utf8_bep_is_operational() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt as _;
        use std::path::PathBuf;
        let mut harness = Harness::new("wf-nonutf8");
        harness.temp = PathBuf::from(OsString::from_vec(vec![0xff]));
        let (code, _, err) = harness.run(&["build", "--output=text"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("unreadable_bep"), "{err}");
    }

    #[test]
    fn build_json_reports_action_counts() {
        let mut harness = Harness::new("wf-build-actions");
        let (code, out, _) = harness.run(&["build", "--output=json"]);
        assert_eq!(code, 0i32, "{out}");
        assert_eq!(finished_actions(&out), None, "{out}");
        harness.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
        let (second_code, second_out, _) = harness.run(&["build", "--output=json"]);
        assert_eq!(second_code, 0i32, "{second_out}");
        assert_eq!(
            finished_actions(&second_out),
            Some(
                serde_json::json!({"created": 10i32, "executed": 4i32, "cache_hits": {"disk": 2i32, "remote": 3i32, "local": 5i32}, "processes": {"total": 9i32, "by_kind": {"disk cache hit": 2i32, "linux-sandbox": 4i32, "remote cache hit": 3i32}}})
            )
        );
    }

    #[test]
    fn build_text_prints_the_process_summary() {
        let mut harness = Harness::new("wf-build-processes");
        harness.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
        let (code, _, err) = harness.run(&["build", "--output=text"]);
        assert_eq!(code, 0i32, "{err}");
        let mut printed = Vec::new();
        print_actions(
            OutputMode::Text { quiet: false },
            &harness.actions,
            &mut printed,
        );
        let text = String::from_utf8(printed).expect("utf8");
        assert!(
            text.starts_with(
                "dx: 9 processes: 2 disk cache hit, 3 remote cache hit, 4 linux-sandbox.\n"
            ),
            "{text}"
        );
        let mut quiet = Vec::new();
        print_actions(
            OutputMode::Text { quiet: true },
            &harness.actions,
            &mut quiet,
        );
        assert!(quiet.is_empty(), "{quiet:?}");
    }

    #[test]
    fn json_reports_action_counts() {
        let harness = Harness::new("wf-test-actions");
        let uri = write_bep_artifact(
            &harness,
            "test.xml",
            br#"<testsuites><testsuite name="s"><testcase name="passes" classname="c"/></testsuite></testsuites>"#,
        );
        let mut counted = Harness {
            raw_bep: Some(vec![test_result_line(
                "//a:t",
                &[(String::from("test.xml"), uri)],
            )]),
            ..harness
        };
        let (code, out, _) = counted.run(&["test", "--output=json"]);
        assert_eq!(code, 0i32, "{out}");
        assert_eq!(finished_actions(&out), None, "{out}");
        counted.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
        let (second_code, second_out, _) = counted.run(&["test", "--output=json"]);
        assert_eq!(second_code, 0i32, "{second_out}");
        assert_eq!(
            finished_actions(&second_out),
            Some(
                serde_json::json!({"created": 10i32, "executed": 4i32, "cache_hits": {"disk": 2i32, "remote": 3i32, "local": 5i32}, "processes": {"total": 9i32, "by_kind": {"disk cache hit": 2i32, "linux-sandbox": 4i32, "remote cache hit": 3i32}}})
            )
        );
    }

    #[test]
    fn workflow_json_lifecycle_and_build_status() {
        let harness = Harness::new("wf-json");
        let (code, out, _) = harness.run(&["build", "--output=json"]);
        assert_eq!(code, 0i32, "{out}");
        assert!(out.contains("command_started"), "{out}");
        assert!(out.contains("command_finished"), "{out}");
    }

    #[test]
    fn workflow_json_removes_stale_default_results_before_an_early_failure() {
        let mut harness = Harness::new("wf-stale-results");
        let stale = harness.workspace.join(".dx/local/results.json");
        fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
        fs::write(&stale, "stale").expect("stale results");
        harness.io_error = true;
        let (code, out, _) = harness.run(&["test", "--output=json"]);
        assert_eq!(code, 1i32, "{out}");
        assert!(out.contains("launch_failed"), "{out}");
        assert!(!stale.exists(), "stale results must not survive: {out}");
    }

    #[test]
    fn workflow_json_removes_stale_default_results_before_a_report_error() {
        for (name, report_args) in [
            (
                "wf-stale-dup",
                &["--report=junit=a.xml", "--report=junit=a.xml"][..],
            ),
            ("wf-stale-bogus", &["--report=bogus=x"][..]),
        ] {
            let harness = Harness::new(name);
            let stale = harness.workspace.join(".dx/local/results.json");
            fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
            fs::write(&stale, "stale").expect("stale results");
            let mut args = vec!["test", "--output=json"];
            args.extend_from_slice(report_args);
            let (code, out, _) = harness.run(&args);
            assert_eq!(code, 2i32, "{name}: {out}");
            assert!(
                !stale.exists(),
                "{name}: stale results must not survive: {out}"
            );
        }
    }

    #[test]
    fn workflow_json_keeps_default_results_when_a_results_report_is_requested() {
        let mut harness = Harness::new("wf-keep-results");
        let stale = harness.workspace.join(".dx/local/results.json");
        fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
        fs::write(&stale, "stale").expect("stale results");
        harness.io_error = true;
        let (code, out, _) = harness.run(&["test", "--output=json", "--report=results=r.json"]);
        assert_eq!(code, 1i32, "{out}");
        assert!(
            stale.exists(),
            "results report run must keep the file: {out}"
        );
        let (second_code, second_out, _) =
            harness.run(&["test", "--output=json", "--report=results=-"]);
        assert_eq!(second_code, 2i32, "{second_out}");
        assert!(
            stale.exists(),
            "stdout results report must keep the file: {second_out}"
        );
    }

    #[test]
    fn workflow_json_build_keeps_stale_results_on_a_report_error() {
        let harness = Harness::new("wf-build-keep-results");
        let stale = harness.workspace.join(".dx/local/results.json");
        fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
        fs::write(&stale, "stale").expect("stale results");
        let (code, out, _) = harness.run(&["build", "--output=json", "--report=bogus=x"]);
        assert_eq!(code, 2i32, "{out}");
        assert!(stale.exists(), "build must keep the file: {out}");
    }

    #[test]
    fn workflow_launch_failure_is_operational() {
        let mut harness = Harness::new("wf-launch");
        harness.io_error = true;
        let (code, _, err) = harness.run(&["build", "--output=text"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("launch_failed"), "{err}");
    }

    #[test]
    fn workflow_signalled_is_operational() {
        let mut harness = Harness::new("wf-signal");
        harness.signalled = true;
        let (code, _, err) = harness.run(&["build", "--output=text"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("bazel_signalled"), "{err}");
    }

    #[test]
    fn startup_options_reach_query_and_build_argv() {
        let harness = Harness::new("wf-startup");
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/a.py", "x = 1\n");
        harness
            .query
            .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
        let inv = invocation(&[
            "build",
            "--bazel-startup-option=--output_base=/tmp/a",
            "--bazel-startup-option=--output_user_root=/tmp/b",
            "pkg/a.py",
        ]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{run:?}");
        let queries = harness.query.calls.borrow();
        assert_eq!(queries.len(), 1, "one rule graph query");
        assert_eq!(
            queries[0],
            vec![
                "bazel".to_owned(),
                "--nohome_rc".to_owned(),
                "--nosystem_rc".to_owned(),
                "--output_base=/tmp/a".to_owned(),
                "--output_user_root=/tmp/b".to_owned(),
                "query".to_owned(),
                "--keep_going".to_owned(),
                "--output=streamed_jsonproto".to_owned(),
                "--proto:output_rule_attrs=aspect_hints,beam,beam_files_dir,crate,dx_tfm_variants,generator_name,size,tags,upstream".to_owned(),
                "--noproto:default_values".to_owned(),
                "--noproto:locations".to_owned(),
                "--noproto:instantiation_stack".to_owned(),
                "--".to_owned(),
                "kind('rule', //...)".to_owned(),
            ]
        );
        assert_eq!(run.argv.len(), 1, "{run:?}");
        let build = &run.argv[0];
        let verb = build
            .iter()
            .position(|arg| arg == "build")
            .expect("build verb");
        assert_eq!(
            &build[..verb],
            &[
                "bazel".to_owned(),
                "--nohome_rc".to_owned(),
                "--nosystem_rc".to_owned(),
                "--output_base=/tmp/a".to_owned(),
                "--output_user_root=/tmp/b".to_owned(),
            ]
        );
    }

    #[test]
    fn invalid_startup_options_fail_before_launch() {
        let harness = Harness::new("wf-startup-bad");
        let (code, _, err) =
            harness.run(&["build", "--bazel-startup-option=--jobs=4", "//app:bin"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("\"jobs\""), "{err}");
        assert!(harness.query.calls.borrow().is_empty());
    }

    #[test]
    fn file_scope_selection_reads_tests_from_the_graph() {
        let harness = Harness::new("wf-test-selection");
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/a.py", "x = 1\n");
        harness.query.script_graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule_of_kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
        ]);
        let inv = invocation(&["test", "pkg/a.py", "--", "--platforms=//:x"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        let queries = harness.query.calls.borrow();
        assert_eq!(queries.len(), 1, "only the rule graph: {queries:?}");
        assert_eq!(queries[0][3], "query", "ownership stays unconfigured");
        for dropped in ["--platforms=//:x", "--config=dx_build_dev"] {
            assert!(
                !queries[0].contains(&dropped.to_owned()),
                "the graph query ignores configuration: {queries:?}"
            );
        }
        assert!(run.argv[0].contains(&"//pkg:unit".to_owned()), "{run:?}");
        assert_eq!(run.argv.len(), 1, "{run:?}");
        let argv = &run.argv[0];
        assert!(argv.contains(&"--platforms=//:x".to_owned()), "{argv:?}");
        assert!(
            argv.contains(&"--config=dx_build_dev".to_owned()),
            "{argv:?}"
        );
    }

    #[test]
    fn file_scope_conflicting_build_mode_is_pre_exec() {
        let harness = Harness::new("wf-test-conflict");
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/a.py", "x = 1\n");
        harness.query.script_graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule_of_kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
        ]);
        let (code, _, err) = harness.run(&["test", "pkg/a.py", "--", "--config=dx_build_release"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("config"), "{err}");
    }
}
