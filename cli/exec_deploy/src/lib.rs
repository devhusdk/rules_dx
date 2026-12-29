use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::stdio::counted;
use dx_exec_core::app_events::{
    application_failed_event, emit_target_operation, target_correlation,
};
use dx_exec_core::common::{
    AppExit, Env, Failure, app_exited_line, app_signalled_line, bazel_exit_event,
    bazel_failure_code, emit_built, emit_event, kept_child, report_failure, resolve_failed,
    run_bazel, run_bazel_app,
};
use dx_exec_core::failure::{error_event_of, report_target_failure};
use dx_output::{
    Excerpt, FinishedCounts, NoticeEvent, OutputMode, SkippedTargets, command_finished,
    command_started, notice_event, skipped_event, with_correlation,
};
use dx_plan::args::{BuildMode, Command, DX_BUILD_MODE_ENV, Invocation, resolve_build_mode};
use dx_plan::plan::quality;
use dx_plan::plan::{BuildPlan, plan_deploy_build, plan_deploy_run, shell_join};
use dx_plan::resolve::DeployInfo;
use dx_plan::resolve::QueryRunner;
use dx_plan::resolve::{
    DeployTarget, ResolveError, check_deployable, deploy_label_hint, release_deployments,
    resolve_deploy,
};
use std::io::Write;
use std::path::Path;

const DEPLOY_LIVE_ENV: &str = "DX_DEPLOY_LIVE";

fn deploy_target(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
) -> Result<DeployTarget, Failure> {
    resolve_deploy(&invocation.targets, invocation.applies()).map_err(|error| {
        let mut failure = Failure::resolve(&error);
        if matches!(error, ResolveError::DeployCount { count: ref _count })
            || matches!(error, ResolveError::DeployScope { scope: ref _scope })
        {
            failure.message.push_str(&deploy_label_hint(
                workspace,
                query_runner,
                &invocation.bazel_startup_options,
            ));
        }
        failure
    })
}

fn deploy_build_mode(invocation: &Invocation, build_mode_raw: &str) -> BuildMode {
    let attr = if build_mode_raw == "NONE" || build_mode_raw == "None" {
        None
    } else {
        BuildMode::parse_attr(build_mode_raw)
    };
    resolve_build_mode(
        invocation.build_mode_flag(),
        attr,
        BuildMode::default_for(Command::Deploy),
    )
}

struct Session<'env, 'input> {
    err: &'env mut dyn Write,
    invocation: &'input Invocation,
    out: &'env mut dyn Write,
    query_runner: &'input dyn QueryRunner,
    runner: &'input dyn dx_process::Runner,
    workspace: &'input Path,
}

impl Session<'_, '_> {
    fn json(&self) -> bool {
        self.invocation.output == OutputMode::Json
    }

    fn start(&mut self) -> Result<(), i32> {
        if !self.json() {
            return Ok(());
        }
        let mode = if self.invocation.applies() {
            "default"
        } else {
            "check"
        };
        emit_built(
            self.out,
            command_started(self.invocation.command.name(), mode),
        )
    }

    fn finish(&mut self, code: i32) -> i32 {
        if self.json()
            && let Err(exit) = emit_event(
                self.out,
                &command_finished(code, &FinishedCounts::default()),
            )
        {
            return kept_child(self.err, code, exit);
        }
        code
    }

    fn note(&mut self, notice: &NoticeEvent, correlation: &str) -> Result<(), i32> {
        if self.json() {
            return emit_built(
                self.out,
                notice_event(notice).and_then(|event| with_correlation(event, correlation)),
            );
        }
        if !self.invocation.quiet {
            dx_output::write_stderr(self.err, format_args!("{}\n", notice.message));
        }
        Ok(())
    }

    fn skipped(&mut self, label: &str, correlation: &str) -> Result<(), i32> {
        let notice = NoticeEvent::info(
            NoticeCode::TargetsSkipped,
            format!("skipped {label}: incompatible with this platform"),
        );
        if !self.json() {
            return self.note(&notice, correlation);
        }
        let groups = [SkippedTargets {
            labels: vec![label.to_owned()],
            reason: None,
        }];
        emit_built(
            self.out,
            skipped_event(&notice, &groups).and_then(|event| with_correlation(event, correlation)),
        )
    }

    fn artifact_notes(
        &mut self,
        label: &str,
        correlation: &str,
        info: &DeployInfo,
    ) -> Result<(), i32> {
        if !info.size_budget.is_empty() {
            let size = size_line(self.workspace, &info.size_stamp, &info.size_budget);
            self.note(
                &NoticeEvent::info(NoticeCode::DeploySize, format!("Size of {label}: {size}")),
                correlation,
            )?;
        }
        if !info.sbom.is_empty() {
            let sbom = sbom_line(self.workspace, &info.sbom);
            self.note(
                &NoticeEvent::info(NoticeCode::DeploySbom, format!("SBOM of {label}: {sbom}")),
                correlation,
            )?;
        }
        Ok(())
    }

    fn publish_note(
        &mut self,
        code: NoticeCode,
        label: &str,
        correlation: &str,
    ) -> Result<(), i32> {
        let publish = publish_command(self.invocation, label);
        let message = if code == NoticeCode::DeployDryRun {
            format!("Dry run of {label} (nothing published; publish with: {publish})")
        } else {
            format!("Validated {label} (built, not published; publish with: {publish})")
        };
        let mut notice = NoticeEvent::info(code, message);
        notice.related_command = Some(publish);
        self.note(&notice, correlation)
    }
}

fn deploy_plans(
    invocation: &Invocation,
    label: &str,
    build_mode: BuildMode,
) -> Result<(BuildPlan, BuildPlan), dx_error::DxError> {
    let options = invocation.agent_quiet_flags();
    let build = plan_deploy_build(
        label,
        &options,
        build_mode,
        &invocation.bazel_startup_options,
    )?;
    plan_deploy_run(
        label,
        &options,
        invocation.app_args(),
        build_mode,
        &invocation.bazel_startup_options,
    )
    .map(|run| (build, run))
}

fn run_deploy_app(
    session: &mut Session<'_, '_>,
    label: &str,
    correlation: &str,
    argv: &[String],
    build_mode: BuildMode,
) -> Result<i32, i32> {
    let live = if session.invocation.applies() {
        "1"
    } else {
        "0"
    };
    let AppExit { code, signal } = run_bazel_app(
        session.invocation,
        session.out,
        session.err,
        session.workspace,
        session.runner,
        argv,
        &[
            (DX_BUILD_MODE_ENV, build_mode.name()),
            (DEPLOY_LIVE_ENV, live),
        ],
    )?;
    if code == 0i32 {
        return Ok(code);
    }
    if session.json() {
        emit_built(
            session.out,
            application_failed_event(label, correlation, code, signal),
        )
        .map_err(|exit| kept_child(session.err, code, exit))?;
    } else {
        match signal {
            Some(signo) => app_signalled_line(session.err, label, signo),
            None => app_exited_line(session.err, label, code),
        }
    }
    Ok(code)
}

#[inline]
#[must_use]
pub fn execute_deploy(invocation: &Invocation, env: Env<'_>) -> i32 {
    // Why: a deployment rule picks its own build mode, so one deploy may build in several.
    dx_process_core::state_loss::expect_mode_switch();
    let workspace = env.workspace;
    let query_runner = env.query_runner;
    let out = env.out;
    let err = env.err;
    let target = match deploy_target(invocation, workspace, query_runner) {
        Ok(target) => target,
        Err(failure) => return report_failure(invocation.output, out, err, &failure),
    };
    let mut session = Session {
        err,
        invocation,
        out,
        query_runner,
        runner: env.runner,
        workspace,
    };
    match target {
        DeployTarget::Label(label) => session
            .start()
            .and_then(|()| deploy_one(&mut session, &label, false)),
        DeployTarget::Release(pattern) => dry_run_release(&mut session, &pattern),
    }
    .map_or_else(|exit| exit, |code| session.finish(code))
}

fn dry_run_release(session: &mut Session<'_, '_>, pattern: &str) -> Result<i32, i32> {
    let output = session.invocation.output;
    let found = release_deployments(
        pattern,
        session.workspace,
        session.query_runner,
        &session.invocation.bazel_startup_options,
    )
    .map_err(|error| resolve_failed(output, session.out, session.err, &error))?;
    session.start()?;
    for line in &found.load_errors {
        dx_output::write_stderr(session.err, format_args!("{line}\n"));
    }
    if found.labels.is_empty() {
        let message = format!("no release deployments in {pattern}");
        if session.json() {
            emit_built(
                session.out,
                notice_event(&NoticeEvent::info(
                    NoticeCode::NoReleaseDeployments,
                    message,
                )),
            )?;
        } else if !session.invocation.quiet {
            dx_output::write_stderr(session.err, format_args!("dx: {message}\n"));
        }
    }
    let mut status = 0i32;
    for label in &found.labels {
        let code = deploy_one(session, label, true)?;
        if status == 0i32 {
            status = code;
        }
    }
    if found.load_errors.is_empty() {
        return Ok(status);
    }
    let message = format!(
        "some packages in {pattern} did not load, so their release deployments did not run"
    );
    if status == 0i32 {
        dx_output::write_stderr(session.err, format_args!("dx: {message}\n"));
        status = 1i32;
    }
    if session.json() {
        let mut failure = Failure::new(ErrorCode::QueryFailed, &message, status);
        failure.phase = Some("resolve");
        failure.excerpt = Some(Box::new(Excerpt {
            text: found.load_errors.join("\n"),
            truncated: false,
        }));
        emit_event(session.out, &error_event_of(&failure)?)?;
    }
    Ok(status)
}

fn deploy_one(session: &mut Session<'_, '_>, label: &str, in_release: bool) -> Result<i32, i32> {
    let invocation = session.invocation;
    let command = invocation.command.name();
    let correlation = target_correlation(command, label);
    if session.json() {
        emit_target_operation(session.out, command, label, &correlation)?;
    }
    let failed = |run: &mut Session<'_, '_>, failure: &Failure| {
        report_target_failure(invocation.output, run.out, run.err, failure, &correlation)
    };
    let info = match check_deployable(
        label,
        deploy_build_mode(invocation, "NONE"),
        session.workspace,
        session.query_runner,
        &invocation.bazel_startup_options,
    ) {
        Ok(info) => info,
        Err(ResolveError::Incompatible { .. }) if in_release => {
            return session.skipped(label, &correlation).map(|()| 0);
        }
        Err(error) => return failed(session, &Failure::resolve(&error)),
    };
    let build_mode = deploy_build_mode(invocation, &info.build_mode_raw);
    let (build_plan, run_plan) = match deploy_plans(invocation, label, build_mode) {
        Ok(plans) => plans,
        Err(error) => {
            return failed(session, &Failure::invalid_arguments(&error.to_string()));
        }
    };
    if invocation.chatty() {
        let summary = if invocation.applies() {
            format!(
                "Running deploy for {label} (build_mode {})",
                build_mode.name()
            )
        } else {
            build_plan.summary
        };
        dx_output::write_stderr(session.err, format_args!("{summary}\n"));
    }
    let built = run_bazel(
        invocation,
        session.out,
        session.err,
        session.workspace,
        session.runner,
        &build_plan.argv,
        &[],
    )?;
    if built != 0i32 {
        if session.json() {
            emit_built(
                session.out,
                bazel_exit_event(
                    bazel_failure_code(built),
                    &format!("bazel build {label} exited {built} (see stderr diagnostics)"),
                    built,
                    "execute",
                )
                .and_then(|event| with_correlation(event, &correlation)),
            )
            .map_err(|exit| kept_child(session.err, built, exit))?;
        }
        return Ok(built);
    }
    if invocation.applies() {
        return run_deploy_app(session, label, &correlation, &run_plan.argv, build_mode);
    }
    session.artifact_notes(label, &correlation, &info)?;
    if !info.has_provider {
        session.publish_note(NoticeCode::DeployValidated, label, &correlation)?;
        return Ok(0);
    }
    let code = run_deploy_app(session, label, &correlation, &run_plan.argv, build_mode)?;
    if code == 0i32 {
        session.publish_note(NoticeCode::DeployDryRun, label, &correlation)?;
    }
    Ok(code)
}

fn publish_command(invocation: &Invocation, label: &str) -> String {
    let mut words = vec!["dx".to_owned(), "deploy".to_owned(), "--apply".to_owned()];
    if invocation.debug {
        words.push("--debug".to_owned());
    }
    if invocation.release {
        words.push("--release".to_owned());
    }
    words.push(label.to_owned());
    if !invocation.app_args().is_empty() {
        let (safe, withheld) = quality::partition_provenance_options(invocation.app_args());
        words.push("--".to_owned());
        words.extend(safe);
        words.extend(withheld);
    }
    shell_join(&words)
}

fn sbom_line(workspace: &Path, sbom: &str) -> String {
    let base = sbom.rsplit('/').next().unwrap_or(sbom);
    dx_sbom::spdx_package_count(&workspace.join(sbom)).map_or_else(
        || format!("{base} is not a readable SPDX document"),
        |count| format!("{base} {}", counted(count, "package", "packages")),
    )
}

fn size_line(workspace: &Path, stamp: &str, budget: &str) -> String {
    let checked = if stamp.is_empty() {
        "size unknown, the target names no size stamp".to_owned()
    } else {
        match read_to_string_if_exists(&workspace.join(stamp)) {
            Ok(Some(text)) => text.trim().to_owned(),
            Ok(None) => format!("size unknown, {stamp} is missing"),
            Err(error) => format!("size unknown, {error}"),
        }
    };
    format!("{checked} (size_budget {budget})")
}

#[cfg(test)]
mod tests {
    use super::{publish_command, size_line};
    use dx_plan::args::parse;
    use std::fs;
    use std::path::Path;

    #[test]
    fn publish_command_keeps_the_mode_flag_and_app_args() {
        let args: Vec<String> = ["deploy", "--release", "//d:prod", "--", "--port=1"]
            .iter()
            .map(ToString::to_string)
            .collect();
        let inv = parse(&args).expect("deploy parses");
        assert_eq!(
            publish_command(&inv, "//d:prod"),
            "dx deploy --apply --release //d:prod -- --port=1"
        );
    }

    #[test]
    fn size_line_without_a_readable_stamp_says_the_size_is_unknown_and_why() {
        let dir = Path::new("/nonexistent-dx-deploy");
        assert_eq!(
            size_line(dir, "", "1MB"),
            "size unknown, the target names no size stamp (size_budget 1MB)"
        );
        assert_eq!(
            size_line(dir, "missing.stamp", "1MB"),
            "size unknown, missing.stamp is missing (size_budget 1MB)"
        );
        let scratch = dx_test_scratch::tempdir("deploy-size-");
        let stamp = scratch.path().join("size.stamp");
        fs::create_dir_all(&stamp).expect("a directory as the stamp");
        let unreadable = fs::read_to_string(&stamp).expect_err("a directory");
        assert_eq!(
            size_line(scratch.path(), "size.stamp", "1MB"),
            format!(
                "size unknown, cannot read {}: {unreadable}; rename or remove the folder with this name (size_budget 1MB)",
                stamp.display()
            )
        );
    }
}
