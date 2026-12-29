extern crate alloc;

mod codegen;
mod environment;
pub mod ide_refresh;
mod prepare;
mod prune;
mod staging;

use dx_error::code::ErrorCode;
use dx_exec_core::common::{
    Env, bazel_exit_event, bazel_failure_code, check_stdout_write, emit_built, emit_event,
    kept_child, operational, pre_exec, read_actions, report_dx_error, resolve_failed, run_bazel,
};
use dx_output::{
    ActionCounts, FinishedCounts, OutputMode, command_finished, command_started, operation_event,
    selection_event,
};
use dx_path::state;
use dx_plan::args::Invocation;
use dx_plan::plan::BuildPlan;
use dx_plan::plan::{bep_path, plan_managed, plan_managed_with_roots};
use dx_plan::resolve::{expand_codegen_roots, repository_codegen_roots};
use dx_process_core::launcher_argv0;
use std::io::Write;
use std::path::{Path, PathBuf};

use ide_refresh::{Failed, Request};
use prepare::{map_commit_error, prepare_error_code, prepare_managed_sides};

pub use codegen::empty_generated_id;
pub use environment::empty_env_id;

struct CollectionPlan {
    bep: PathBuf,
    op_scope: Option<Vec<String>>,
    plan: BuildPlan,
}

#[must_use]
#[inline]
pub fn execute_managed(invocation: &Invocation, env: Env<'_>) -> i32 {
    execute(invocation, env, true)
}

#[must_use]
#[inline]
pub fn execute_managed_setup(invocation: &Invocation, env: Env<'_>) -> i32 {
    execute(invocation, env, false)
}

fn execute(invocation: &Invocation, mut env: Env<'_>, editor_files: bool) -> i32 {
    debug_assert!(
        invocation.command.is_managed(),
        "managed dispatch guards commands"
    );
    if !invocation.command.is_managed() {
        return pre_exec(
            invocation.output,
            env.out,
            env.err,
            &dx_process::unsupported_command(invocation.command.name()).to_string(),
        );
    }
    let json = invocation.output == OutputMode::Json;
    let CollectionPlan {
        plan,
        bep,
        op_scope,
    } = match plan_collection(invocation, &mut env) {
        Ok(planned) => planned,
        Err(exit) => return exit,
    };
    if json && let Err(exit) = announce_collection(invocation, env.out, op_scope.as_deref()) {
        return exit;
    }
    if !json
        && invocation.chatty()
        && let Err(exit) = check_stdout_write(writeln!(env.out, "{}", plan.summary))
    {
        return exit;
    }
    let bazel_code = match run_bazel(
        invocation,
        env.out,
        env.err,
        env.workspace,
        env.runner,
        &plan.argv,
        &[],
    ) {
        Ok(code) => code,
        Err(exit) => {
            dx_atomic_fs::discard_file(&bep);
            return exit;
        }
    };
    let action_counts = read_actions(&bep, env.actions);
    if bazel_code != 0i32 {
        dx_atomic_fs::discard_file(&bep);
        if json {
            return report_collection_failure(
                &mut env,
                bazel_code,
                op_scope.as_deref(),
                action_counts,
            );
        }
        return bazel_code;
    }
    let committed = match commit_collection(invocation, &mut env, &bep) {
        Ok(committed) => committed,
        Err(exit) => return exit,
    };
    finish_collection(invocation, env, editor_files, action_counts, committed)
}

fn finish_collection(
    invocation: &Invocation,
    env: Env<'_>,
    editor_files: bool,
    action_counts: Option<ActionCounts>,
    (pair, outcome, previous): (dx_setup::SetupPair, dx_setup::CommitOutcome, Option<String>),
) -> i32 {
    let Env {
        workspace,
        query_runner,
        out,
        err,
        proc_root,
        runner,
        tree,
        ..
    } = env;
    prune::prune_and_warn(
        workspace,
        proc_root,
        previous.as_deref(),
        invocation.output,
        out,
        err,
    );
    if editor_files {
        ide_refresh::refresh_and_warn(
            &Request {
                failed: Failed::Retry,
                program: launcher_argv0(),
                query_runner,
                startup: &invocation.bazel_startup_options,
                tree,
                vars: runner.vars(),
            },
            invocation.output,
            invocation.chatty(),
            out,
            err,
        );
    }
    if invocation.output == OutputMode::Json {
        return announce_selection(out, &pair, action_counts);
    }
    if invocation.chatty() {
        return describe_selection(invocation, out, &pair, outcome);
    }
    0
}

fn announce_collection(
    invocation: &Invocation,
    out: &mut dyn Write,
    op_scope: Option<&[String]>,
) -> Result<(), i32> {
    emit_built(out, command_started(invocation.command.name(), "default"))?;
    emit_built(
        out,
        operation_event(invocation.command.name(), "collect", op_scope),
    )
}

fn plan_collection(invocation: &Invocation, env: &mut Env<'_>) -> Result<CollectionPlan, i32> {
    let scope = dx_setup::resolve_scope(&invocation.targets)
        .map_err(|error| pre_exec(invocation.output, env.out, env.err, &error.to_string()))?;
    let bep = bep_path(env.temp_dir, env.pid, env.nonce);
    let Some(bep_text) = bep.to_str() else {
        return Err(operational(
            invocation,
            env.out,
            env.err,
            ErrorCode::UnreadableBep,
            &dx_exec_core::common::temp_path_not_utf8(dx_path::host::Os::host()),
        ));
    };
    let mut expanded: Option<Vec<String>> = None;
    let mut repository: Vec<String> = Vec::new();
    let resolved = match scope {
        dx_setup::SetupScope::Exact(ref label) => expand_codegen_roots(
            label,
            env.workspace,
            env.query_runner,
            &invocation.bazel_startup_options,
        )
        .map(|roots| expanded = Some(roots)),
        dx_setup::SetupScope::Repository => repository_codegen_roots(
            env.workspace,
            env.query_runner,
            &invocation.bazel_startup_options,
        )
        .map(|roots| repository = roots),
    };
    if let Err(error) = resolved {
        return Err(resolve_failed(invocation.output, env.out, env.err, &error));
    }
    let bazel_options = invocation.quiet_bazel_options();
    let plan = match expanded {
        Some(ref roots) => plan_managed_with_roots(
            invocation.command,
            roots,
            &bazel_options,
            bep_text,
            &invocation.bazel_startup_options,
        ),
        None => plan_managed(
            invocation.command,
            &scope,
            &repository,
            &bazel_options,
            bep_text,
            &invocation.bazel_startup_options,
        ),
    }
    .map_err(|error| pre_exec(invocation.output, env.out, env.err, &format!("{error}")))?;
    let op_scope: Option<Vec<String>> = match (&scope, expanded) {
        (_, Some(roots)) => Some(roots),
        (dx_setup::SetupScope::Exact(label), None) => Some(vec![label.clone()]),
        (dx_setup::SetupScope::Repository, None) => None,
    };
    Ok(CollectionPlan {
        bep,
        op_scope,
        plan,
    })
}

fn report_collection_failure(
    env: &mut Env<'_>,
    bazel_code: i32,
    op_scope: Option<&[String]>,
    action_counts: Option<ActionCounts>,
) -> i32 {
    let scope_text = op_scope.map_or_else(|| "//...".to_owned(), |scope| scope.join(" "));
    if let Err(exit) = emit_built(
        env.out,
        bazel_exit_event(
            bazel_failure_code(bazel_code),
            &format!(
                "Bazel collection build failed with exit {bazel_code} for {scope_text} (see stderr diagnostics)"
            ),
            bazel_code,
            "collect",
        ),
    ) {
        return kept_child(env.err, bazel_code, exit);
    }
    let finished = command_finished(bazel_code, &with_actions(action_counts));
    if let Err(exit) = emit_event(env.out, &finished) {
        return kept_child(env.err, bazel_code, exit);
    }
    bazel_code
}

fn commit_collection(
    invocation: &Invocation,
    env: &mut Env<'_>,
    bep: &Path,
) -> Result<(dx_setup::SetupPair, dx_setup::CommitOutcome, Option<String>), i32> {
    let workspace = env.workspace;
    let prepared = match prepare_managed_sides(workspace, workspace, bep) {
        Ok(prepared) => prepared,
        Err(error) => {
            dx_atomic_fs::discard_file(bep);
            return Err(report_dx_error(
                invocation.output,
                env.out,
                env.err,
                prepare_error_code(&error),
                &error,
            ));
        }
    };
    let before = dx_setup::read_current_pair(workspace)
        .ok()
        .flatten()
        .map(|pair| dx_setup::setup_hex(&pair));
    let (pair, outcome) = match dx_setup::commit_prepared(workspace, prepared.sides) {
        Ok(committed) => committed,
        Err(error) => {
            let code = if matches!(error, dx_setup::CommitError::NoCapability) {
                ErrorCode::NoCapability
            } else {
                ErrorCode::ManagedCommitFailed
            };
            let error_2 = map_commit_error(error);
            dx_atomic_fs::discard_file(bep);
            return Err(report_dx_error(
                invocation.output,
                env.out,
                env.err,
                code,
                &error_2,
            ));
        }
    };
    drop(prepared.leases);
    dx_atomic_fs::discard_file(bep);
    let targets: String = invocation
        .targets
        .iter()
        .flat_map(|target| [target.as_str(), "\n"])
        .collect();
    if let Err(error) =
        dx_atomic_fs::write_dx_file(&state::sync_targets_path(workspace), targets.as_bytes())
    {
        tracing::info!(%error, "cannot record the sync targets");
    }
    let previous = before.filter(|hex| *hex != dx_setup::setup_hex(&pair));
    Ok((pair, outcome, previous))
}

fn announce_selection(
    out: &mut dyn Write,
    pair: &dx_setup::SetupPair,
    action_counts: Option<ActionCounts>,
) -> i32 {
    let setup_id = dx_setup::setup_hex(pair);
    if let Err(exit) = emit_built(
        out,
        selection_event(
            &setup_id,
            pair.environment.as_str(),
            pair.generated.as_str(),
        ),
    ) {
        return exit;
    }
    if let Err(exit) = emit_event(out, &command_finished(0, &with_actions(action_counts))) {
        return exit;
    }
    0
}

fn describe_selection(
    invocation: &Invocation,
    out: &mut dyn Write,
    pair: &dx_setup::SetupPair,
    outcome: dx_setup::CommitOutcome,
) -> i32 {
    let setup = dx_setup::setup_hex(pair);
    let verb = if outcome == dx_setup::CommitOutcome::AlreadyCurrent {
        "already selected"
    } else {
        "selected"
    };
    let written = writeln!(
        out,
        "dx {}: {verb} setup {setup} (environment {}, generated {})",
        invocation.command.name(),
        pair.environment.as_str(),
        pair.generated.as_str(),
    );
    match check_stdout_write(written) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
}

fn with_actions(actions: Option<ActionCounts>) -> FinishedCounts {
    FinishedCounts {
        actions,
        ..FinishedCounts::default()
    }
}
