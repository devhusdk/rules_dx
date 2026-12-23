use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_error::stdio::counted;
use dx_exec_core::common::{
    AppExit, Env, Failure, app_exited_line, app_signalled_line, pre_exec, report_failure,
    resolve_failed, run_bazel, run_bazel_app,
};
use dx_plan::args::{BuildMode, Command, DX_BUILD_MODE_ENV, Invocation, resolve_build_mode};
use dx_plan::plan::quality;
use dx_plan::plan::{BuildPlan, plan_deploy_build, plan_deploy_run, shell_join};
use dx_plan::reports::plan_reports;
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

fn write_artifact_notes(err: &mut dyn Write, workspace: &Path, label: &str, info: &DeployInfo) {
    if !info.size_budget.is_empty() {
        dx_output::write_stderr(
            err,
            format_args!(
                "Size of {label}: {}\n",
                size_line(workspace, &info.size_stamp, &info.size_budget)
            ),
        );
    }
    if !info.sbom.is_empty() {
        dx_output::write_stderr(
            err,
            format_args!("SBOM of {label}: {}\n", sbom_line(workspace, &info.sbom)),
        );
    }
}

fn deploy_plans(
    invocation: &Invocation,
    label: &str,
    build_mode: BuildMode,
) -> Result<(BuildPlan, BuildPlan), dx_error::DxError> {
    let build = plan_deploy_build(label, build_mode, &invocation.bazel_startup_options)?;
    plan_deploy_run(
        label,
        invocation.app_args(),
        build_mode,
        &invocation.bazel_startup_options,
    )
    .map(|run| (build, run))
}

fn run_deploy_app(
    invocation: &Invocation,
    (out, err): (&mut dyn Write, &mut dyn Write),
    (workspace, runner): (&Path, &dyn dx_process::Runner),
    label: &str,
    argv: &[String],
    build_mode: BuildMode,
) -> Result<i32, i32> {
    let live = if invocation.applies() { "1" } else { "0" };
    let app = run_bazel_app(
        invocation,
        out,
        err,
        workspace,
        runner,
        argv,
        &[
            (DX_BUILD_MODE_ENV, build_mode.name()),
            (DEPLOY_LIVE_ENV, live),
        ],
    )?;
    match app {
        AppExit {
            signal: Some(signo),
            ..
        } => app_signalled_line(err, label, signo),
        AppExit { code: 0i32, .. } => {}
        AppExit { code, .. } => app_exited_line(err, label, code),
    }
    Ok(app.code)
}

#[inline]
#[must_use]
pub fn execute_deploy(invocation: &Invocation, env: Env<'_>) -> i32 {
    let workspace = env.workspace;
    let query_runner = env.query_runner;
    let out = env.out;
    let err = env.err;
    let planned_reports = match plan_reports(
        workspace,
        invocation.command,
        &invocation.reports,
        &invocation.output,
    ) {
        Ok(planned) => planned,
        Err(error) => return pre_exec(invocation.output, out, err, &error.to_string()),
    };
    debug_assert!(planned_reports.is_empty(), "dx deploy takes no --report");
    let target = match deploy_target(invocation, workspace, query_runner) {
        Ok(target) => target,
        Err(failure) => return report_failure(invocation.output, out, err, &failure),
    };
    let label = match target {
        DeployTarget::Label(label) => label,
        DeployTarget::Release(pattern) => {
            return dry_run_release(
                invocation,
                (out, err),
                env.runner,
                query_runner,
                workspace,
                &pattern,
            );
        }
    };
    deploy_one(
        invocation,
        (out, err),
        env.runner,
        query_runner,
        workspace,
        &label,
    )
    .unwrap_or_else(|exit| exit)
}

fn dry_run_release(
    invocation: &Invocation,
    (out, err): (&mut dyn Write, &mut dyn Write),
    runner: &dyn dx_process::Runner,
    query_runner: &dyn QueryRunner,
    workspace: &Path,
    pattern: &str,
) -> i32 {
    let found = match release_deployments(
        pattern,
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
    ) {
        Ok(found) => found,
        Err(error) => return resolve_failed(invocation.output, out, err, &error),
    };
    for line in &found.load_errors {
        dx_output::write_stderr(err, format_args!("{line}\n"));
    }
    if found.labels.is_empty() && !invocation.quiet {
        dx_output::write_stderr(
            err,
            format_args!("dx: no release deployments in {pattern}\n"),
        );
    }
    let mut status = 0i32;
    for label in &found.labels {
        match deploy_one(
            invocation,
            (out, err),
            runner,
            query_runner,
            workspace,
            label,
        ) {
            Ok(0i32) => {}
            Ok(code) => {
                if status == 0i32 {
                    status = code;
                }
            }
            Err(exit) => return exit,
        }
    }
    if status == 0i32 && !found.load_errors.is_empty() {
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: some packages in {pattern} did not load, so their release deployments did not run\n"
            ),
        );
        status = 1i32;
    }
    status
}

fn deploy_one(
    invocation: &Invocation,
    (out, err): (&mut dyn Write, &mut dyn Write),
    runner: &dyn dx_process::Runner,
    query_runner: &dyn QueryRunner,
    workspace: &Path,
    label: &str,
) -> Result<i32, i32> {
    let info = match check_deployable(
        label,
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
    ) {
        Ok(info) => info,
        Err(error) => return Ok(resolve_failed(invocation.output, out, err, &error)),
    };
    let build_mode = deploy_build_mode(invocation, &info.build_mode_raw);
    let (build_plan, run_plan) = match deploy_plans(invocation, label, build_mode) {
        Ok(plans) => plans,
        Err(error) => return Ok(pre_exec(invocation.output, out, err, &error.to_string())),
    };
    if !invocation.quiet {
        let summary = if invocation.applies() {
            format!(
                "Running deploy for {label} (build_mode {})",
                build_mode.name()
            )
        } else {
            build_plan.summary.clone()
        };
        dx_output::write_stderr(err, format_args!("{summary}\n"));
    }
    let built = run_bazel(
        invocation,
        out,
        err,
        workspace,
        runner,
        &build_plan.argv,
        &[],
    )?;
    if built != 0i32 {
        return Ok(built);
    }
    if !invocation.applies() && !invocation.quiet {
        write_artifact_notes(err, workspace, label, &info);
    }
    if !invocation.applies() && !info.has_provider {
        if !invocation.quiet {
            dx_output::write_stderr(
                err,
                format_args!(
                    "Validated {label} (built, not published; publish with: {})\n",
                    publish_command(invocation, label)
                ),
            );
        }
        return Ok(0);
    }
    let code = run_deploy_app(
        invocation,
        (out, err),
        (workspace, runner),
        label,
        &run_plan.argv,
        build_mode,
    )?;
    if code == 0i32 && !invocation.applies() && !invocation.quiet {
        dx_output::write_stderr(
            err,
            format_args!(
                "Dry run of {label} (nothing published; publish with: {})\n",
                publish_command(invocation, label)
            ),
        );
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
                "size unknown, cannot read {}: {unreadable} (size_budget 1MB)",
                stamp.display()
            )
        );
    }
}
