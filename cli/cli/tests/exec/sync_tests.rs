use super::test_support::{
    Harness, build_metrics_line, commit_clean_pair, event, event_kinds, finished_actions,
    finished_event, json_events, managed_shard_bep, quiet_proc,
};
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_atomic_fs::lease::GenerationUse;
use dx_exec_sync::{empty_env_id, empty_generated_id};
use dx_path::state;
use dx_setup::{ENVIRONMENTS_DIR_NAME, GENERATED_DIR_NAME, read_current_pair};
use dx_testing::cli::graph_rule_from;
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
fn sync_builds_editor_files_for_rules_but_not_for_stray_files() {
    let harness = Harness::new("sync-editor-files");
    let builds = || {
        let calls = harness.query.calls.borrow();
        calls
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg == "build"))
            .count()
    };
    dx_test_scratch::write_file(&harness.workspace, "app/main.ts", "");
    let (code, out, err) = harness.run(&["sync"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(builds(), 0, "{err}");
    dx_test_scratch::write_file(&harness.workspace, "app/BUILD.bazel", "app()\n");
    harness.query.stand_rules(
        0,
        &[graph_rule_from(
            "//app",
            "@@rules_dx+//typescript/private:defs.bzl%ts_project",
            &[],
        )],
    );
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
        out.contains("Running sync for //core/codegen:result_proto //core/codegen:result_proto_rs"),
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
    harness.query.cannot_start.set(true);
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
    let pointer = harness.workspace.join(".cache/dx/setups/current");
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
    assert_eq!(error["exit_code"], serde_json::json!(3i32), "{out}");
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

#[test]
fn managed_live_invalid_codegen_shard_fails_closed() {
    let mut harness = Harness::new("managed-bad-codegen-shard");
    let shard = harness.temp.join("bad.dxcodegen.pb");
    fs::write(&shard, b"not a codegen shard").expect("shard");
    harness.raw_bep = Some(managed_shard_bep(&shard, dx_codegen::OUTPUT_GROUP));
    let (code, _, err) = harness.run(&["sync"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: invalid_result: invalid codegen plan"),
        "{err}"
    );
    assert_eq!(
        read_current_pair(&harness.workspace).expect("read current"),
        None,
        "collection failure commits nothing"
    );
}

#[test]
fn managed_live_invalid_env_shard_fails_closed() {
    let mut harness = Harness::new("managed-bad-env-shard");
    let shard = harness.temp.join("bad.dxenv.pb");
    fs::write(&shard, b"not an env shard").expect("shard");
    harness.raw_bep = Some(managed_shard_bep(&shard, dx_env_plan::OUTPUT_GROUP));
    let (code, _, err) = harness.run(&["sync"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: invalid_result: invalid env plan"),
        "{err}"
    );
    assert_eq!(
        read_current_pair(&harness.workspace).expect("read current"),
        None,
        "collection failure commits nothing"
    );
}
