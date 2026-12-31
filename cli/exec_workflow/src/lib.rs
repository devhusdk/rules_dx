mod profile_report;
mod run;
mod test_filter;

pub use run::execute_run_until;

use dx_adopt::SourceTree;
use dx_bep::Foreign;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::ActionTally;
use dx_exec_core::common::{
    BAZEL_NO_TESTS, BuildReadout, Env, bazel_failure_code, check_stdout_write, emit_bazel_exit,
    emit_built, emit_event, emit_started, flush_out, kept_child, operational, pre_exec,
    read_build_metrics, remove_scratch, report_dx_error, resolve_failed, run_bazel,
    run_bazel_watched, warn_scope_excluded,
};
use dx_exec_core::failure::{report_bazel_next, report_failure, stopped_bazel};
use dx_exec_deploy::execute_deploy;
use dx_exec_reports::build_failures::report_build_failures;
use dx_exec_reports::failure_reports::write_failure_reports;
use dx_exec_reports::skipped_targets::{read_skipped, skipped_notice};
use dx_exec_test_reports::{
    LiveTests, Streamed, TestReportsRequest, execute_test_reports, report_without_tests,
};
use dx_output::{
    ActionCounts, FinishedCounts, NoticeEvent, OutputMode, command_finished, command_started,
    notice_event,
};
use dx_path::state;
use dx_plan::args::{Command, Invocation};
use dx_plan::plan::BuildPlan;
use dx_plan::plan::{
    WorkflowVerb, bep_path, host_platform_key, plan_workflow, platform_option, results_path, run_id,
};
use dx_plan::reports::{Destination, PlannedReport, StandardFormat, plan_reports};
use dx_plan::resolve::QueryRunner;
use dx_plan::resolve::ResolvedScope;
use dx_plan::resolve::{
    ResolveError, exclude_test_support, platform_rounds, resolve, resolve_for_test,
};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

struct PlatformBuild {
    bep: PathBuf,
    plan: BuildPlan,
    platform: String,
}

#[derive(Debug, Clone, Copy)]
pub struct FinishedTests<'run> {
    pub bep: &'run Path,
    pub code: i32,
    pub foreign: &'run Foreign,
    pub started: Instant,
    pub stopped: bool,
}

#[derive(Clone, Copy)]
enum Prior<'run> {
    NoTests,
    Tests(FinishedTests<'run>),
}

struct Launch<'a> {
    argv: &'a [String],
    bep: &'a Path,
    excluded: &'a [String],
    finished: Option<FinishedTests<'a>>,
    platform_builds: &'a [PlatformBuild],
    query_runner: &'a dyn QueryRunner,
    reports: &'a ReportSet,
    run_id: &'a str,
    runner: &'a dyn dx_process::Runner,
    tally: &'a ActionTally,
    targets: &'a [String],
    testless: bool,
    trace: Option<&'a str>,
    tree: &'a SourceTree,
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
    verb: WorkflowVerb,
    workspace: &'a Path,
}

struct BuildTail<'a> {
    actions: Option<ActionCounts>,
    bazel_code: i32,
    bep: &'a Path,
    failure_reports: &'a [PlannedReport],
    platform: Option<&'a str>,
    workspace: &'a Path,
}

#[inline]
#[must_use]
pub fn execute_workflow(invocation: &Invocation, env: Env<'_>) -> i32 {
    run_workflow(invocation, env, &mut false, &mut false)
}

#[inline]
#[must_use]
pub fn execute_workflow_phase(invocation: &Invocation, env: Env<'_>) -> (i32, bool, bool) {
    let mut complete = false;
    let mut host = false;
    let code = run_workflow(invocation, env, &mut complete, &mut host);
    (code, complete, host)
}

#[inline]
#[must_use]
pub fn report_finished_tests(
    invocation: &Invocation,
    env: Env<'_>,
    tests: FinishedTests<'_>,
) -> (i32, bool, bool) {
    let mut complete = false;
    let mut host = false;
    let prior = Some(Prior::Tests(tests));
    let code = execute_configured(invocation, env, prior, &mut complete, &mut host);
    (code, complete, host)
}

#[must_use]
pub fn report_known_no_tests(invocation: &Invocation, env: Env<'_>) -> (i32, bool, bool) {
    let mut complete = false;
    let mut host = false;
    let prior = Some(Prior::NoTests);
    let code = execute_configured(invocation, env, prior, &mut complete, &mut host);
    (code, complete, host)
}

fn run_workflow(
    invocation: &Invocation,
    env: Env<'_>,
    complete: &mut bool,
    host: &mut bool,
) -> i32 {
    if invocation.command == Command::Run {
        return run::execute_run(invocation, env);
    }
    if invocation.command == Command::Deploy {
        return execute_deploy(invocation, env);
    }
    execute_configured(invocation, env, None, complete, host)
}

fn execute_configured(
    invocation: &Invocation,
    env: Env<'_>,
    prior: Option<Prior<'_>>,
    complete: &mut bool,
    host: &mut bool,
) -> i32 {
    if invocation.command != Command::Coverage {
        return execute_checked(invocation, env, prior, complete, host);
    }
    match with_coverage_minimums(invocation, env.workspace) {
        Ok(configured) => execute_checked(&configured, env, prior, complete, host),
        Err(error) => resolve_failed(invocation.output, env.out, env.err, &error),
    }
}

fn with_coverage_minimums(
    invocation: &Invocation,
    workspace: &Path,
) -> Result<Invocation, ResolveError> {
    let settings = dx_settings::load(workspace).map_err(ResolveError::Config)?;
    let mut configured = invocation.clone();
    configured.coverage_minimums = settings.coverage;
    Ok(configured)
}

fn execute_checked(
    invocation: &Invocation,
    env: Env<'_>,
    prior: Option<Prior<'_>>,
    complete: &mut bool,
    host: &mut bool,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        tree,
        pid,
        nonce,
        out,
        err,
        actions,
        ..
    } = env;
    let run_id = run_id(pid, nonce, temp_dir);
    let reports = match plan_report_set(invocation, workspace) {
        Ok(reports) => reports,
        Err(message) => return pre_exec(invocation.output, out, err, &message),
    };
    let resolved = match resolve_scope(invocation, tree, query_runner, out, err) {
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
            ErrorCode::UnreadableBep,
            &dx_exec_core::common::temp_path_not_utf8(dx_path::host::Os::host()),
        );
    };
    let scope = OptionScope {
        query_runner,
        resolved: &resolved,
        run_id: &run_id,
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
    let platform_builds = if invocation.all_platforms {
        match plan_platform_builds(invocation, &scope, &bazel_options, &bep_text, out, err) {
            Ok(builds) => builds,
            Err(exit) => return exit,
        }
    } else {
        Vec::new()
    };
    if let Err(exit) = announce_plan(invocation, out, reports.stdout, &plan.summary) {
        return exit;
    }
    if let Err(exit) = warn_scope_excluded(invocation.output, out, err, &resolved.kept) {
        return exit;
    }
    let finished = match prior {
        Some(Prior::Tests(tests)) => Some(tests),
        Some(Prior::NoTests) | None => None,
    };
    let launch = Launch {
        argv: &plan.argv,
        bep: finished.map_or(bep.as_path(), |tests| tests.bep),
        excluded: &resolved.excluded,
        finished,
        platform_builds: &platform_builds,
        query_runner,
        reports: &reports,
        run_id: &run_id,
        runner,
        tally: actions,
        targets: &resolved.targets,
        testless: matches!(prior, Some(Prior::NoTests)),
        trace: trace.as_deref(),
        tree,
        verb,
        whole_repo: resolved.targets == ["//..."],
        workspace,
    };
    launch_plan(invocation, &launch, out, err, complete, host)
}

fn plan_platform_builds(
    invocation: &Invocation,
    scope: &OptionScope<'_>,
    bazel_options: &[String],
    bep_text: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Vec<PlatformBuild>, i32> {
    let rounds = platform_rounds(
        scope.resolved,
        host_platform_key().as_deref(),
        scope.workspace,
        scope.query_runner,
        &invocation.bazel_startup_options,
    )
    .map_err(|error| resolve_failed(invocation.output, out, err, &error))?;
    rounds
        .into_iter()
        .enumerate()
        .map(|(index, round)| {
            let bep = format!("{bep_text}.{index}");
            let mut options = vec![platform_option(&round.platform)];
            options.extend_from_slice(bazel_options);
            let plan = plan_for(invocation, scope.verb, &round.resolved, &options, &bep)
                .map_err(|error| pre_exec(invocation.output, out, err, &error.to_string()))?;
            Ok(PlatformBuild {
                bep: PathBuf::from(bep),
                plan,
                platform: round.platform,
            })
        })
        .collect()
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
        targets,
        verb,
        bep,
        trace,
        reports,
        run_id,
        whole_repo,
        argv,
        tree,
        finished,
        excluded,
        testless,
        ..
    } = *launch;
    let mut streamed = Streamed::default();
    if testless
        && whole_repo
        && trace.is_none()
        && reports.failure.is_empty()
        && launch.platform_builds.is_empty()
    {
        return report_without_tests(TestReportsRequest {
            actions: None,
            bazel_code: BAZEL_NO_TESTS,
            bep,
            err,
            excluded,
            failure_reports: &reports.failure,
            invocation,
            joined: None,
            out,
            planned_reports: &reports.planned,
            query_runner,
            results_complete: complete,
            results_reports: &reports.results,
            run_id,
            stdout_report: reports.stdout,
            streamed: &streamed,
            targets,
            verb,
            whole_repo,
            workspace,
        });
    }
    tree.forget();
    dx_adopt::FileSnapshot::forget();
    let ran = if let Some(tests) = finished {
        if tests.stopped {
            LiveTests::new(workspace, bep, verb, invocation.output, tests.started).poll(
                out,
                err,
                Instant::now(),
                true,
            );
            Err(report_failure(
                invocation.output,
                out,
                err,
                &stopped_bazel(),
            ))
        } else {
            Ok(tests.code)
        }
    } else if matches!(verb, WorkflowVerb::Test | WorkflowVerb::Coverage) {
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
            remove_scratch(bep);
            *host = true;
            return exit;
        }
    };
    let readout = if finished.is_some() {
        BuildReadout::default()
    } else {
        read_build_metrics(bep, tally)
    };
    let action_counts = readout.counts;
    if let Some(profile) = trace
        && let Err(exit) = announce_profile(
            invocation,
            workspace,
            out,
            err,
            profile,
            readout.totals,
            action_counts.clone(),
        )
    {
        remove_scratch(bep);
        return kept_child(err, bazel_code, exit);
    }
    if matches!(
        verb,
        WorkflowVerb::Build | WorkflowVerb::Fetch | WorkflowVerb::Vendor
    ) {
        let first = BuildTail {
            actions: action_counts,
            bazel_code,
            bep,
            failure_reports: &reports.failure,
            platform: None,
            workspace,
        };
        return match build_platforms(invocation, launch, first, out, err, host) {
            Ok(tail) => finish_build(invocation, out, err, tail),
            Err(exit) => exit,
        };
    }
    execute_test_reports(TestReportsRequest {
        actions: action_counts,
        bazel_code,
        bep,
        err,
        excluded,
        failure_reports: &reports.failure,
        invocation,
        joined: finished.map(|tests| tests.foreign),
        out,
        planned_reports: &reports.planned,
        query_runner,
        results_complete: complete,
        results_reports: &reports.results,
        run_id,
        stdout_report: reports.stdout,
        streamed: &streamed,
        targets,
        verb,
        whole_repo,
        workspace,
    })
}

fn build_platforms<'a>(
    invocation: &Invocation,
    launch: &Launch<'a>,
    first: BuildTail<'a>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    host: &mut bool,
) -> Result<BuildTail<'a>, i32> {
    let mut last = first;
    for build in launch.platform_builds {
        if last.bazel_code != 0i32 {
            break;
        }
        let noted = skipped_notice(
            invocation.output,
            last.platform,
            out,
            err,
            &read_skipped(last.bep),
        );
        remove_scratch(last.bep);
        noted?;
        if invocation.output != OutputMode::Json {
            let summary = format!("{} (platform {})", build.plan.summary, build.platform);
            announce_plan(invocation, out, launch.reports.stdout, &summary)?;
        }
        let ran = run_bazel(
            invocation,
            out,
            err,
            launch.workspace,
            launch.runner,
            &build.plan.argv,
            &[],
        );
        let bazel_code = ran.inspect_err(|_exit| {
            remove_scratch(&build.bep);
            *host = true;
        })?;
        let counts = read_build_metrics(&build.bep, launch.tally).counts;
        last = BuildTail {
            actions: match (last.actions, counts) {
                (Some(before), Some(added)) => Some(before + added),
                (before, added) => before.or(added),
            },
            bazel_code,
            bep: &build.bep,
            platform: Some(&build.platform),
            ..last
        };
    }
    Ok(last)
}

fn plan_report_set(invocation: &Invocation, workspace: &Path) -> Result<ReportSet, String> {
    let results_default = invocation.output == OutputMode::Json
        && !invocation.plan_only
        && !matches!(invocation.command, Command::Build | Command::Fetch)
        && !invocation
            .reports
            .iter()
            .any(|report| StandardFormat::parse(&report.format) == Some(StandardFormat::Results));
    if results_default {
        remove_scratch(&results_path(workspace));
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
        resolved,
        workspace,
        query_runner,
        run_id,
    } = *scope;
    let mut bazel_options = invocation.quiet_bazel_options();
    if matches!(verb, WorkflowVerb::Test | WorkflowVerb::Coverage)
        && let Err(error) = test_filter::rust_filter_args(
            invocation.raw_bazel_options(),
            &resolved.targets,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
        )
        .map(|extra| bazel_options.extend(extra))
    {
        return Err(resolve_failed(invocation.output, out, err, &error));
    }
    let trace = start_profile(invocation, workspace, run_id, &mut bazel_options, out, err)?;
    Ok((bazel_options, trace))
}

fn resolve_scope(
    invocation: &Invocation,
    tree: &SourceTree,
    query_runner: &dyn QueryRunner,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<ResolvedScope, i32> {
    let startup_options = &invocation.bazel_startup_options;
    let resolved = match invocation.command {
        Command::Build | Command::Fetch => {
            resolve(&invocation.targets, tree, query_runner, startup_options)
        }
        Command::Test => resolve_for_test(&invocation.targets, tree, query_runner, startup_options),
        Command::Coverage => {
            resolve_for_test(&invocation.targets, tree, query_runner, startup_options).and_then(
                |resolved| {
                    exclude_test_support(resolved, tree.root(), query_runner, startup_options)
                },
            )
        }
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

pub(crate) fn start_profile(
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
            ErrorCode::TimingsUnavailable,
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
        bep,
        bazel_code,
        actions,
        failure_reports,
        platform,
    } = tail;
    if bazel_code != 0i32
        && let Err(exit) = report_build_failures(bep, invocation.output, out, err)
    {
        remove_scratch(bep);
        return kept_child(err, bazel_code, exit);
    }
    if let Err(exit) = skipped_notice(invocation.output, platform, out, err, &read_skipped(bep)) {
        remove_scratch(bep);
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
    remove_scratch(bep);
    let reports_ok = match reports {
        Ok(landed) => landed,
        Err(exit) => return kept_child(err, bazel_code, exit),
    };
    let code = if bazel_code == 0i32 && !reports_ok {
        1i32
    } else {
        bazel_code
    };
    if invocation.output != OutputMode::Json {
        if bazel_code != 0i32 {
            report_bazel_next(err, bazel_code);
        }
    } else if let Err(exit) =
        emit_build_completion(invocation, platform, out, bazel_code, code, actions)
    {
        return kept_child(err, code, exit);
    }
    code
}

fn prepare_trace(workspace: &Path, run_id: &str) -> Result<String, DxError> {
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

pub(crate) fn announce_profile(
    invocation: &Invocation,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
    trace: &str,
    totals: Option<dx_bep::BuildTotals>,
    counts: Option<ActionCounts>,
) -> Result<(), i32> {
    let cache = counts.map(|count| profile_report::CacheUse {
        executed: count.executed,
        disk: count.disk,
        remote: count.remote,
        local: count.local,
    });
    let bytes = totals.as_ref().and_then(|found| found.bytes_received);
    let parsed = profile_report::open_trace(Path::new(trace))
        .map_err(|error| error.to_string())
        .and_then(|opened| {
            profile_report::build(opened, cache, bytes).map_err(|error| error.to_string())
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
                    ..NoticeEvent::warning(NoticeCode::TimingsUnreadable, message)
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
            ..NoticeEvent::info(NoticeCode::TimingsReport, value.to_string())
        };
        return emit_built(out, notice_event(&notice));
    }
    if invocation.chatty() {
        dx_output::write_stderr(err, format_args!("{}\n", report.text()));
    }
    Ok(())
}

fn emit_build_completion(
    invocation: &Invocation,
    platform: Option<&str>,
    out: &mut dyn Write,
    bazel_code: i32,
    code: i32,
    actions: Option<ActionCounts>,
) -> Result<(), i32> {
    if bazel_code != 0i32 {
        let built_for = platform.map_or_else(String::new, |name| format!(" for {name}"));
        emit_bazel_exit(
            out,
            bazel_failure_code(bazel_code),
            &format!(
                "Bazel {}{built_for} failed with exit {bazel_code} (see stderr diagnostics)",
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
#[cfg(test)]
mod test_support;
