use super::profile_report;
use super::run::execute_run;
use crate::exec::test_filter;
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
    ActionCounts, FinishedCounts, NoticeEvent, OutputMode, command_finished, command_started,
    notice_event,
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
    if invocation.plan_only {
        return list_resolved(invocation, &resolved, out);
    }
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
            &dx_exec_core::common::temp_path_not_utf8(dx_path::host::Os::host()),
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

fn list_resolved(invocation: &Invocation, resolved: &ResolvedScope, out: &mut dyn Write) -> i32 {
    if invocation.output == OutputMode::Json {
        let started = command_started(invocation.command.name(), "default").map(|mut event| {
            if let Some(map) = event.as_object_mut() {
                drop(map.insert("targets".to_owned(), resolved.targets.clone().into()));
            }
            event
        });
        if let Err(exit) = emit_built(out, started) {
            return exit;
        }
        return match emit_event(out, &command_finished(0, &FinishedCounts::default())) {
            Ok(()) => 0,
            Err(exit) => exit,
        };
    }
    let listing = resolved
        .targets
        .iter()
        .fold(String::new(), |mut text, label| {
            text.push_str(label);
            text.push('\n');
            text
        });
    match check_stdout_write(out.write_all(listing.as_bytes())) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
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
    dx_adopt::FileSnapshot::forget();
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
    if let Err(error) = dx_atomic_fs::write_scratch(&report_file, format!("{value}\n").as_bytes()) {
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
mod filter_tests;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod options_tests;
#[cfg(test)]
mod profile_tests;
#[cfg(test)]
mod results_tests;
