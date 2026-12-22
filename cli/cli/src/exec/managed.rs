use super::managed_prepare::{map_commit_error, prepare_error_code, prepare_managed_sides};
use dx_exec_core::common::{
    CODE_MANAGED_COMMIT_FAILED, CODE_MANAGED_NO_CAPABILITY, CODE_UNREADABLE_BEP, Env,
    bazel_exit_event, bazel_failure_code, check_stdout_write, emit_built, emit_event, kept_child,
    operational, pre_exec, read_actions, report_dx_error, resolve_failed, run_bazel,
};
use dx_output::{
    ActionCounts, FinishedCounts, OutputMode, command_finished, command_started, operation_event,
    selection_event,
};
use dx_path::state;
use dx_plan::args::Invocation;
use dx_plan::plan::BuildPlan;
use dx_plan::plan::{bep_path, plan_managed, plan_managed_with_roots};
use dx_plan::resolve::expand_codegen_roots;
use std::io::Write;
use std::path::{Path, PathBuf};

struct CollectionPlan {
    bep: PathBuf,
    op_scope: Option<Vec<String>>,
    plan: BuildPlan,
}

pub(crate) fn execute_managed(invocation: &Invocation, mut env: Env<'_>) -> i32 {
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
    finish_collection(invocation, env, json, action_counts, committed)
}

fn finish_collection(
    invocation: &Invocation,
    env: Env<'_>,
    json: bool,
    action_counts: Option<ActionCounts>,
    (pair, outcome, previous): (dx_setup::SetupPair, dx_setup::CommitOutcome, Option<String>),
) -> i32 {
    let Env {
        workspace,
        query_runner,
        out,
        err,
        proc_root,
        runner: _runner,
        temp_dir: _temp_dir,
        tree,
        pid: _pid,
        nonce: _nonce,
        ci: _ci,
        audit_today: _audit_today,
        actions: _actions,
        edit_commit_json: _edit_commit_json,
    } = env;
    super::sync_prune::prune_and_warn(
        workspace,
        proc_root,
        previous.as_deref(),
        invocation.output,
        out,
        err,
    );
    super::ide_refresh::refresh_and_warn(
        tree,
        query_runner,
        &invocation.bazel_startup_options,
        invocation.output,
        out,
        err,
    );
    if json {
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
            CODE_UNREADABLE_BEP,
            &dx_exec_core::common::temp_path_not_utf8(dx_path::host::Os::host()),
        ));
    };
    let expanded: Option<Vec<String>> = match scope {
        dx_setup::SetupScope::Exact(ref label) => match expand_codegen_roots(
            label,
            env.workspace,
            env.query_runner,
            &invocation.bazel_startup_options,
        ) {
            Ok(roots) => Some(roots),
            Err(error) => {
                return Err(resolve_failed(invocation.output, env.out, env.err, &error));
            }
        },
        dx_setup::SetupScope::Repository => None,
    };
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
                CODE_MANAGED_NO_CAPABILITY
            } else {
                CODE_MANAGED_COMMIT_FAILED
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
        dx_atomic_fs::write_atomic(&state::sync_targets_path(workspace), targets.as_bytes())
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

#[cfg(test)]
mod tests {
    use super::super::managed_codegen::{empty_generated_id, stage_codegen_side};
    use super::super::managed_env::{empty_env_id, stage_env_side};
    use super::super::test_support::{
        Harness, build_metrics_line, commit_clean_pair, event, event_kinds, finished_actions,
        finished_event, json_events, quiet_proc,
    };
    use core::time::Duration;
    use dx_atomic_fs::lease;
    use dx_atomic_fs::lease::GenerationUse;
    use dx_path::state;
    use dx_setup::{ENVIRONMENTS_DIR_NAME, GENERATED_DIR_NAME, read_current_pair};
    use std::fs;

    #[test]
    fn sync_shell_flag_is_a_usage_error() {
        let harness = Harness::new("sync-shell-flag");
        let (code, out, err) = harness.run(&["sync", "--shell=direnv"]);
        assert_eq!(code, 2i32, "{out}{err}");
    }

    #[test]
    fn managed_live_empty_selection_commits_with_empty_counterparts() {
        {
            let command = "sync";
            let name = format!("managed-commit-{command}");
            let harness = Harness::new(&name);
            let (code, out, err) = harness.run(&[command]);
            assert_eq!(code, 0i32, "{out}{err}");
            assert!(
                out.contains(&format!("Running {command} for //...")),
                "{out}"
            );
            assert!(out.contains("selected setup "), "{out}");
            assert_eq!(err, "", "{err}");
            assert_eq!(
                harness.seen_env.borrow().len(),
                1,
                "committed selection launches one Bazel build"
            );
            let pair = read_current_pair(&harness.workspace)
                .expect("read current")
                .expect("selection committed");
            assert_eq!(pair.environment, empty_env_id());
            assert_eq!(pair.generated, empty_generated_id());
            for side in [ENVIRONMENTS_DIR_NAME, GENERATED_DIR_NAME] {
                let id = match side {
                    GENERATED_DIR_NAME => pair.generated.as_str(),
                    _ => pair.environment.as_str(),
                };
                assert!(
                    state::local_dir(&harness.workspace)
                        .join(side)
                        .join(id)
                        .is_dir(),
                    "{command} stages its {side} generation"
                );
            }
            let (code_5, out_4, err_4) = harness.run(&[command]);
            assert_eq!(code_5, 0i32, "{out_4}{err_4}");
            assert!(out_4.contains("already selected setup "), "{out_4}");
            assert_eq!(err_4, "", "{err_4}");
        }
    }

    #[test]
    fn sync_builds_editor_files_for_sources_but_not_for_ignored_files() {
        let harness = Harness::new("sync-editor-files");
        let builds = || {
            let calls = harness.query.calls.borrow();
            calls
                .iter()
                .filter(|argv| argv.iter().any(|arg| arg == "build"))
                .count()
        };
        dx_test_scratch::write_file(&harness.workspace, ".gitignore", "node_modules/\n");
        dx_test_scratch::write_file(&harness.workspace, "node_modules/x/index.ts", "");
        let (code, out, err) = harness.run(&["sync"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(builds(), 0, "{err}");
        dx_test_scratch::write_file(&harness.workspace, "app/main.ts", "");
        let (code_2, out_2, err_2) = harness.run(&["sync"]);
        assert_eq!(code_2, 0i32, "{out_2}{err_2}");
        assert_eq!(builds(), 1, "{err_2}");
    }

    #[test]
    fn sync_prunes_the_superseded_setup() {
        let mut harness = Harness::new("sync-prunes-superseded");
        harness.proc_root = quiet_proc(&harness);
        let old = commit_clean_pair(&harness, '1', '2');
        let (code, out, err) = harness.run(&["sync"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(err, "", "{err}");
        let dx_dir = state::local_dir(&harness.workspace);
        assert!(!dx_dir.join("setups").join(&old).exists(), "{out}");
        assert!(
            !dx_dir
                .join(ENVIRONMENTS_DIR_NAME)
                .join("1".repeat(64))
                .exists()
        );
        assert!(
            !dx_dir
                .join(GENERATED_DIR_NAME)
                .join("2".repeat(64))
                .exists()
        );
        let pair = read_current_pair(&harness.workspace)
            .expect("read current")
            .expect("selection committed");
        let current = dx_setup::setup_hex(&pair);
        assert!(dx_dir.join("setups").join(current).exists());
        for side in [ENVIRONMENTS_DIR_NAME, GENERATED_DIR_NAME] {
            let entries = fs::read_dir(dx_dir.join(side))
                .expect("list generations")
                .count();
            assert_eq!(entries, 1, "{side} keeps only the current generation");
        }
    }

    #[test]
    fn sync_keeps_a_leased_generation() {
        let mut harness = Harness::new("sync-keeps-leased");
        harness.proc_root = quiet_proc(&harness);
        drop(commit_clean_pair(&harness, '1', '2'));
        let dx_dir = state::local_dir(&harness.workspace);
        let leased_hex = "2".repeat(64);
        let _lease = lease::acquire_shared(
            &dx_dir,
            GenerationUse::Generated,
            &leased_hex,
            Duration::from_secs(10),
        )
        .expect("hold a reader lease");
        let (code, out, err) = harness.run(&["sync"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(dx_dir.join(GENERATED_DIR_NAME).join(&leased_hex).exists());
        assert!(
            !dx_dir
                .join(ENVIRONMENTS_DIR_NAME)
                .join("1".repeat(64))
                .exists()
        );
    }

    #[test]
    fn sync_keeps_current_and_previous_when_observation_is_unavailable() {
        let mut harness = Harness::new("sync-unobserved");
        harness.proc_root = harness.workspace.join("no-such-proc");
        let older = commit_clean_pair(&harness, '1', '2');
        let previous = commit_clean_pair(&harness, '3', '4');
        let (code, out, err) = harness.run(&["sync"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let dx_dir = state::local_dir(&harness.workspace);
        assert!(!dx_dir.join("setups").join(older).exists());
        assert!(dx_dir.join("setups").join(previous).exists());
        for (side, gone, kept) in [
            (ENVIRONMENTS_DIR_NAME, '1', '3'),
            (GENERATED_DIR_NAME, '2', '4'),
        ] {
            let dir = dx_dir.join(side);
            assert!(!dir.join(gone.to_string().repeat(64)).exists(), "{side}");
            assert!(dir.join(kept.to_string().repeat(64)).exists(), "{side}");
            let entries = fs::read_dir(&dir).expect("list generations").count();
            assert_eq!(
                entries, 2,
                "{side} keeps the current and previous generation"
            );
        }
    }

    #[test]
    fn already_current_sync_keeps_everything_when_observation_is_unavailable() {
        let mut harness = Harness::new("sync-unobserved-current");
        harness.proc_root = harness.workspace.join("no-such-proc");
        let older = commit_clean_pair(&harness, '1', '2');
        let (code, out, err) = harness.run(&["sync"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let (code_4, out_3, err_3) = harness.run(&["sync"]);
        assert_eq!(code_4, 0i32, "{out_3}{err_3}");
        let dx_dir = state::local_dir(&harness.workspace);
        assert!(dx_dir.join("setups").join(older).exists());
    }

    #[test]
    fn managed_live_exact_sides_commit_with_empty_counterparts() {
        {
            let command = "sync";
            let name = format!("managed-exact-{command}");
            let harness = Harness::new(&name);
            harness.query.script_stdout("\n");
            let (code, out, err) = harness.run(&[command, "//a:one"]);
            assert_eq!(code, 0i32, "{out}{err}");
            assert!(out.contains("selected setup "), "{out}");
            let pair = read_current_pair(&harness.workspace)
                .expect("read current")
                .expect("selection committed");
            assert_eq!(pair.environment, empty_env_id());
            assert_eq!(pair.generated, empty_generated_id());
        }
    }

    fn prost_fixture_graph() -> Vec<String> {
        use dx_testing::cli::graph_rule_of_kind;
        vec![
            graph_rule_of_kind(
                "//core/codegen:result_proto",
                "proto_library",
                &["//core/codegen:result.proto"],
                &[],
            ),
            graph_rule_of_kind(
                "//core/codegen:result_proto_rs",
                "rust_prost_library",
                &["//core/codegen:result_proto"],
                &[],
            ),
        ]
    }

    #[test]
    fn managed_exact_env_expands_bare_schema_to_projections() {
        let harness = Harness::new("managed-expand-live");
        harness.query.script_graph(&prost_fixture_graph());
        let (code, out, err) = harness.run(&["sync", "//core/codegen:result_proto"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            out.contains(
                "Running sync for //core/codegen:result_proto //core/codegen:result_proto_rs"
            ),
            "{out}"
        );
        assert!(out.contains("selected setup "), "{out}");
    }

    #[test]
    fn the_sync_after_a_build_keeps_the_targets_dx_sync_was_given() {
        let harness = Harness::new("managed-sync-targets");
        harness.query.script_graph(&prost_fixture_graph());
        let (code, out, err) = harness.run(&["sync", "//core/codegen:result_proto"]);
        assert_eq!(code, 0i32, "{out}{err}");
        harness.build_argv.borrow_mut().clear();
        harness.query.script_graph(&prost_fixture_graph());
        let (code_2, out_2, err_2) = harness.run(&["build"]);
        assert_eq!(code_2, 0i32, "{out_2}{err_2}");
        let argv = harness.build_argv.borrow().clone();
        assert_eq!(argv.len(), 2, "{argv:?}");
        assert!(
            argv[1]
                .iter()
                .any(|arg| arg == "//core/codegen:result_proto_rs"),
            "{argv:?}"
        );
    }

    #[test]
    fn managed_exact_expansion_query_that_cannot_start_is_operational() {
        let harness = Harness::new("managed-expand-launch");
        let (code, _, err) = harness.run(&["sync", "//core/codegen:result_proto"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("query_launch_failed"), "{err}");
        assert!(
            harness.seen_env.borrow().is_empty(),
            "expansion failure launches nothing"
        );
    }

    #[test]
    fn managed_exact_env_expansion_failure_is_pre_exec() {
        use dx_plan::resolve::QueryResult;

        let harness = Harness::new("managed-expand-fail");
        harness.query.outputs.borrow_mut().push(QueryResult {
            code: Some(2i32),
            stdout: Vec::new(),
            stderr: b"query failed: blah".to_vec(),
        });
        let (code, _, err) = harness.run(&["sync", "//core/codegen:result_proto"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("query failed: blah"), "{err}");
        assert!(
            harness.seen_env.borrow().is_empty(),
            "expansion failure launches nothing"
        );
    }

    #[test]
    fn managed_live_quiet_commit_prints_nothing() {
        let harness = Harness::new("managed-quiet-commit");
        let (code, out, err) = harness.run(&["sync", "--quiet"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(out, "", "{out}");
        assert_eq!(err, "", "{err}");
        assert!(
            read_current_pair(&harness.workspace)
                .expect("read current")
                .is_some(),
            "quiet still commits"
        );
    }

    #[test]
    fn managed_live_malformed_current_fails_commit_without_mutation() {
        let harness = Harness::new("managed-bad-current");
        let (code, _, _) = harness.run(&["sync"]);
        assert_eq!(code, 0i32);
        let generations = state::local_dir(&harness.workspace).join(GENERATED_DIR_NAME);
        assert!(generations.is_dir(), "first commit stages generations");
        let pointer = harness.workspace.join(".dx/local/setups/current");
        dx_test_scratch::remove_directory_link(&pointer).expect("remove pointer");
        fs::write(&pointer, "not a symlink").expect("file pointer");
        let (code_3, _, err) = harness.run(&["sync"]);
        assert_eq!(code_3, 1i32, "{err}");
        assert!(err.contains("dx: managed_commit_failed:"), "{err}");
        assert!(
            generations.is_dir(),
            "commit failure preserves staged cache"
        );
        assert_eq!(
            fs::read(&pointer).expect("pointer bytes"),
            b"not a symlink",
            "commit failure leaves the malformed pointer untouched"
        );
    }

    #[test]
    fn managed_empty_sides_derive_the_managed_empty_identities() {
        let workspace = dx_test_scratch::tempdir("dx-exec-test-managed-empty-sides-ws-");
        let workspace_2 = workspace.path();
        let codegen_plan = dx_codegen::collect_plan(&[]).expect("empty codegen plan");
        let (staged, _lease) =
            stage_codegen_side(workspace_2, workspace_2, &codegen_plan).expect("stage");
        assert_eq!(staged, empty_generated_id());
        let env_plan = dx_env_plan::collect_plan(&[]).expect("empty env plan");
        let (staged_2, _held) = stage_env_side(workspace_2, &env_plan).expect("stage");
        assert_eq!(staged_2, empty_env_id());
        let values = fs::read_to_string(
            state::local_dir(workspace_2)
                .join(ENVIRONMENTS_DIR_NAME)
                .join(empty_env_id().as_str())
                .join("values.json"),
        )
        .expect("values");
        assert_eq!(values, "{}");
    }

    #[test]
    fn managed_live_launch_failure_is_operational() {
        let harness = Harness {
            io_error: true,
            ..Harness::new("managed-launch-failed")
        };
        let (code, _, err) = harness.run(&["sync"]);
        assert_eq!(code, 1i32);
        assert!(err.contains("dx: launch_failed: failed to launch Bazel"));
    }

    #[test]
    fn managed_live_signalled_bazel_is_operational() {
        let harness = Harness {
            signalled: true,
            ..Harness::new("managed-signalled")
        };
        let (code, _, err) = harness.run(&["sync"]);
        assert_eq!(code, 1i32);
        assert!(err.contains("dx: bazel_signalled: Bazel terminated by signal"));
    }

    #[test]
    fn managed_live_bazel_failure_returns_exit_verbatim() {
        let harness = Harness {
            bazel_code: 3,
            ..Harness::new("managed-bazel-failed")
        };
        let (code, out, err) = harness.run(&["sync"]);
        assert_eq!(code, 3i32, "{out}{err}");
        assert!(out.contains("Running sync for //..."), "{out}");
    }

    #[test]
    fn managed_live_missing_bep_is_operational() {
        let harness = Harness {
            skip_bep: true,
            ..Harness::new("managed-missing-bep")
        };
        let (code, _, err) = harness.run(&["sync"]);
        assert_eq!(code, 1i32);
        assert!(err.contains("dx: unreadable_bep: failed to read build events"));
    }

    #[test]
    fn managed_live_malformed_bep_is_operational() {
        let harness = Harness {
            bep_tail: dx_bep_testing::UNDECODABLE_FRAME.to_vec(),
            raw_bep: Some(Vec::new()),
            ..Harness::new("managed-bad-bep")
        };
        let (code, _, err) = harness.run(&["sync"]);
        assert_eq!(code, 1i32);
        assert!(err.contains("dx: invalid_bep: invalid build events"));
    }

    #[test]
    fn managed_policy_conflict_fails_before_execution() {
        let harness = Harness::new("managed-conflict");
        let (code, _, _) = harness.run(&["sync", "--", "--aspects=//other.bzl%aspect"]);
        assert_eq!(code, 2i32);
        assert!(
            harness.seen_env.borrow().is_empty(),
            "policy conflict launches nothing"
        );
    }

    #[test]
    fn managed_live_json_streams_selection() {
        {
            let command = "sync";
            let name = format!("managed-live-json-{command}");
            let harness = Harness::new(&name);
            let (code, out, err) = harness.run(&[command, "--output=json"]);
            assert_eq!(code, 0i32, "{out}{err}");
            let events = json_events(&out);
            let kinds = event_kinds(&events);
            assert_eq!(
                kinds,
                vec![
                    "command_started",
                    "operation",
                    "selection",
                    "command_finished"
                ]
            );
            let selection = event(&events, "selection");
            for field in ["setup_id", "environment_id", "codegen_id"] {
                let value = selection[field].as_str().expect("hex");
                assert_eq!(value.len(), 64, "{selection}");
                assert!(
                    value
                        .chars()
                        .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
                );
            }
            assert_eq!(
                events.last().expect("finished")["exit_code"],
                serde_json::json!(0i32)
            );
            assert_eq!(err, "", "{err}");
        }
    }

    #[test]
    fn managed_live_json_bazel_failure_emits_explainer() {
        let harness = Harness {
            bazel_code: 3,
            ..Harness::new("managed-json-bazel-fail")
        };
        let (code, out, _) = harness.run(&["sync", "--output=json"]);
        assert_eq!(code, 3i32, "{out}");
        let events = json_events(&out);
        let error = event(&events, "error");
        assert_eq!(error["code"], serde_json::json!("bazel_failed"), "{out}");
        assert_eq!(error["cause"], serde_json::json!("bazel"), "{out}");
        assert_eq!(error["status"], serde_json::json!(3i32), "{out}");
        assert_eq!(error["phase"], serde_json::json!("collect"), "{out}");
        assert_eq!(finished_event(&events)["exit_code"], 3i32, "{out}");
    }

    #[test]
    fn managed_check_current_selection_succeeds_without_touching_state() {
        {
            let command = "sync";
            let name = format!("managed-check-current-{command}");
            let harness = Harness::new(&name);
            let (code, _, err) = harness.run(&[command]);
            assert_eq!(code, 0i32, "{err}");
            let before = read_current_pair(&harness.workspace)
                .expect("read current")
                .expect("selection committed");
            let (code_2, out, err_2) = harness.run(&[command]);
            assert_eq!(code_2, 0i32, "{out}{err_2}");
            assert!(out.contains("already selected setup "), "{out}");
            assert_eq!(err_2, "", "{err_2}");
            assert_eq!(
                read_current_pair(&harness.workspace)
                    .expect("reread current")
                    .expect("selection kept"),
                before,
                "{command} check keeps the committed selection"
            );
        }
    }

    #[test]
    fn sync_json_reports_action_counts() {
        let mut harness = Harness::new("managed-actions");
        let (_, out, _) = harness.run(&["sync", "--output=json"]);
        assert_eq!(finished_actions(&out), None, "{out}");
        harness.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
        let (code, out_2, err) = harness.run(&["sync", "--output=json"]);
        assert_eq!(code, 0i32, "{out_2}{err}");
        assert_eq!(
            finished_actions(&out_2),
            Some(
                serde_json::json!({"created": 10i32, "executed": 4i32, "cache_hits": {"disk": 2i32, "remote": 3i32, "local": 5i32}, "processes": {"total": 9i32, "by_kind": {"disk cache hit": 2i32, "linux-sandbox": 4i32, "remote cache hit": 3i32}}})
            )
        );
    }
}
