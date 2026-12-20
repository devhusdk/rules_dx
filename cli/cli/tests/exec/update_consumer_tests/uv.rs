use super::harness::UV_MODULE;
use super::harness::consumer_harness;
use super::harness::run_consumer;
use super::harness::run_with;
use super::harness::uv_call;
use crate::test_support::Harness;
use crate::test_support::PYPROJECT;
use crate::test_support::UV_LOCK;
use crate::test_support::event_codes;
use crate::test_support::event_kinds;
use crate::test_support::json_events;
use crate::update_live::ScriptRunner;
use dx_plan::resolve::QueryResult;
use dx_process::root_lock;
use std::fs;
use std::path::Path;

#[test]
fn consumer_bare_check_runs_configured_sets_and_no_phantoms() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) = run_consumer(&["update"], &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("Running update --check for deps-frontend, deps-worker"),
        "{out}"
    );
    assert!(
        out.contains("deps-frontend lockfile current (apps/frontend/uv.lock)"),
        "{out}"
    );
    assert!(
        out.contains("deps-worker lockfile current (services/worker/uv.lock)"),
        "{out}"
    );
    for phantom in [
        "cargo",
        "pnpm",
        "maven",
        "nuget",
        "examples/",
        "third_party/",
        "core/quality/tools",
    ] {
        assert!(!out.contains(phantom), "phantom {phantom} in {out}");
    }
    assert_eq!(err, "", "{err}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![
            uv_call(true, "apps/frontend"),
            uv_call(true, "services/worker")
        ]
    );
    assert_eq!(runner.hermetic_envs.borrow().len(), 2);
    for env in runner.hermetic_envs.borrow().iter() {
        assert!(
            env.iter()
                .all(|entry| dx_exec_core::common::is_network_env(&entry.0)
                    || (cfg!(windows)
                        && ["SYSTEMROOT", "TEMP", "TMP", "USERPROFILE"]
                            .contains(&entry.0.as_str()))),
            "{env:?}"
        );
    }
}

#[test]
fn consumer_without_pinned_uv_is_unavailable_and_never_clean() {
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let (code, out, err, _) = run_consumer(&["update"], &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("backend_unavailable"), "{err}");
    assert!(err.contains("DX_UV_BIN"), "{err}");
    assert!(err.contains("PATH is never searched"), "{err}");
    assert!(!out.contains("lockfile current"), "{out}");
    assert!(runner.calls.borrow().is_empty());
    let mut runner_apply = ScriptRunner::new(&[]);
    runner_apply.pinned = false;
    let (code_29, out_11, err_29, _) =
        run_consumer(&["update", "--apply", "deps-worker"], &runner_apply);
    assert_eq!(code_29, 1i32, "{out_11}{err_29}");
    assert!(err_29.contains("backend_unavailable"), "{err_29}");
    assert!(!out_11.contains("updated deps-worker"), "{out_11}");
    assert!(runner_apply.calls.borrow().is_empty());
}

fn script_resolution(harness: &Harness, base: &Path, rel: &str) {
    let file = base.join(rel);
    dx_testing::write(&file, b"");
    harness.query.outputs.borrow_mut().push(QueryResult {
        code: Some(0i32),
        stderr: Vec::new(),
        stdout: format!("{rel}\n").into_bytes(),
    });
    harness.query.script_info(&base.to_string_lossy());
}

#[test]
fn consumer_unset_uv_resolves_through_bazel_once_for_every_set() {
    let base = dx_test_scratch::tempdir("dx-exec-test-uv-fallback-");
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let harness = consumer_harness("fallback", UV_MODULE, true);
    script_resolution(&harness, base.path(), "external/x/uv");
    script_resolution(&harness, base.path(), "external/x/python3");
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let calls = harness.query.calls.borrow();
    assert_eq!(calls.len(), 2, "one cquery per tool: {calls:?}");
    assert!(calls[0].contains(&"@dx_tools//:uv".to_owned()), "{calls:?}");
    assert!(
        !calls[0]
            .iter()
            .any(|arg| arg.contains("repository_disable"))
    );
    let launched = runner.calls.borrow();
    assert_eq!(launched.len(), 2, "{launched:?}");
    let uv = base.path().join("external").join("x").join("uv");
    assert_eq!(launched[0][0], uv.to_string_lossy());
    assert_eq!(launched[1][0], uv.to_string_lossy());
}

#[test]
fn consumer_offline_check_disables_repository_downloads_for_resolution() {
    let base = dx_test_scratch::tempdir("dx-exec-test-uv-offline-");
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let harness = consumer_harness("offline", UV_MODULE, true);
    script_resolution(&harness, base.path(), "external/x/uv");
    script_resolution(&harness, base.path(), "external/x/python3");
    let (code, out, err) = run_with(&["update", "--offline"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let calls = harness.query.calls.borrow();
    assert!(!calls.is_empty());
    for call in calls.iter() {
        assert!(
            call.contains(&"--repository_disable_download".to_owned()),
            "{call:?}"
        );
        assert!(!call.contains(&"--nofetch".to_owned()), "{call:?}");
    }
}

#[test]
fn consumer_failed_resolution_is_unavailable_with_the_detail_and_queried_once() {
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let harness = consumer_harness("resolve-fails", UV_MODULE, true);
    harness
        .query
        .script_failure(1, "ERROR: no such repository '@dx_tools'\n");
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("backend_unavailable"), "{err}");
    assert!(err.contains("DX_UV_BIN"), "{err}");
    assert!(err.contains("PATH is never searched"), "{err}");
    assert!(err.contains("no such repository"), "{err}");
    assert_eq!(harness.query.calls.borrow().len(), 1);
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn consumer_resolved_uv_with_the_wrong_version_is_rejected() {
    let base = dx_test_scratch::tempdir("dx-exec-test-uv-wrong-version-");
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    runner.version = Some("uv 0.1.0".to_owned());
    let harness = consumer_harness("wrong-version", UV_MODULE, true);
    script_resolution(&harness, base.path(), "external/x/uv");
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("backend_unavailable"), "{err}");
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn consumer_rejected_applies_never_query_bazel() {
    for flag in ["--offline", "--frozen"] {
        let mut runner = ScriptRunner::new(&[]);
        runner.pinned = false;
        let harness = consumer_harness("rejected", UV_MODULE, true);
        let (_, out, err) = run_with(
            &["update", "--apply", flag, "deps-worker"],
            &runner,
            &harness,
        );
        assert!(
            harness.query.calls.borrow().is_empty(),
            "{flag}: {out}{err}"
        );
        assert!(harness.query.info_calls.borrow().is_empty());
    }
}

#[test]
fn consumer_backend_unavailable_reports_its_code() {
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let (code, out, err, _) = run_consumer(&["update", "--output=json"], &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let codes = event_codes(&events);
    assert!(codes.contains(&"backend_unavailable"), "{out}");
    assert!(!codes.contains(&"update_failed"), "{out}");
    for args in [&["update"][..], &["update", "--apply", "deps-worker"][..]] {
        let mut runner_each = ScriptRunner::new(&[]);
        runner_each.pinned = false;
        let (code_28, out_10, err_28, _) = run_consumer(args, &runner_each);
        assert_eq!(code_28, 1i32, "{out_10}{err_28}");
        assert!(err_28.contains("dx: backend_unavailable:"), "{err_28}");
        assert!(!err_28.contains("dx: update_failed:"), "{err_28}");
    }
}

#[test]
fn consumer_uv_of_another_version_is_unavailable_and_never_clean() {
    for version in [None, Some("uv 0.11.0".to_owned())] {
        let mut runner = ScriptRunner::new(&[]);
        runner.version = version;
        let (code, out, err, _) = run_consumer(&["update"], &runner);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("backend_unavailable"), "{err}");
        assert!(err.contains("uv 0.13.7"), "{err}");
        assert!(!out.contains("lockfile current"), "{out}");
        assert!(runner.calls.borrow().is_empty());
    }
}

#[test]
fn consumer_failed_uv_fails_its_set_and_keeps_the_others() {
    let runner = ScriptRunner::new(&[("consumer-uv:apps/frontend", Some(1i32))]);
    let (code, out, err, _) = run_consumer(&["update"], &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("failed to check deps-frontend: updater exited 1"),
        "{err}"
    );
    assert!(
        out.contains("deps-worker lockfile current (services/worker/uv.lock)"),
        "{out}"
    );
    assert!(!out.contains("deps-frontend lockfile current"), "{out}");
    assert_eq!(runner.calls.borrow().len(), 2);
    let runner_10 = ScriptRunner::new(&[("consumer-uv:services/worker", None)]);
    let (code_27, out_9, err_27, _) =
        run_consumer(&["update", "--apply", "deps-worker"], &runner_10);
    assert_eq!(code_27, 1i32, "{out_9}{err_27}");
    assert!(
        err_27.contains("failed to update deps-worker: updater terminated by signal"),
        "{err_27}"
    );
    let mut runner_io = ScriptRunner::new(&[]);
    runner_io.io_error = true;
    let (code_26, out_8, err_26, _) = run_consumer(&["update", "deps-worker"], &runner_io);
    assert_eq!(code_26, 1i32, "{out_8}{err_26}");
    assert!(err_26.contains("failed to launch updater"), "{err_26}");
}

#[test]
fn consumer_uv_settings_outside_the_closure_are_unsupported() {
    let harness = consumer_harness("settings", UV_MODULE, true);
    harness.write_source(
        "apps/frontend/uv.toml",
        "exclude-newer = \"2020-01-01T00:00:00Z\"\n",
    );
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("apps/frontend/uv.toml exists"), "{err}");
    assert!(
        out.contains("deps-worker lockfile current (services/worker/uv.lock)"),
        "{out}"
    );
    assert_eq!(
        *runner.calls.borrow(),
        vec![uv_call(true, "services/worker")]
    );
    let harness_2 = consumer_harness("tool-uv", UV_MODULE, true);
    harness_2.write_source(
        "services/worker/pyproject.toml",
        &format!("{PYPROJECT}\n[tool.uv]\nindex-url = \"https://example.invalid/simple\"\n"),
    );
    let runner_9 = ScriptRunner::new(&[]);
    let (code_25, out_7, err_25) =
        run_with(&["update", "--apply", "deps-worker"], &runner_9, &harness_2);
    assert_eq!(code_25, 1i32, "{out_7}{err_25}");
    assert!(err_25.contains("update_set_unsupported"), "{err_25}");
    assert!(err_25.contains("[tool.uv] index-url"), "{err_25}");
    assert!(runner_9.calls.borrow().is_empty());
}

#[test]
fn consumer_partial_update_restores_its_own_locks() {
    let runner = ScriptRunner::new(&[("consumer-uv:services/worker", Some(1i32))]);
    let (code, out, err, _) = run_consumer(&["update", "--apply"], &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("update_recovery"), "{err}");
    assert!(err.contains("dx update --apply deps-worker"), "{err}");
    assert!(
        err.contains("git checkout -- apps/frontend/uv.lock"),
        "{err}"
    );
    assert!(!err.contains("nothing to roll back"), "{err}");
}

#[test]
fn consumer_selective_update_runs_one_directory() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) = run_consumer(&["update", "--apply", "deps-worker"], &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("Running update for deps-worker"), "{out}");
    assert!(
        out.contains("updated deps-worker (services/worker/uv.lock)"),
        "{out}"
    );
    assert!(!out.contains("deps-frontend"), "{out}");
    assert_eq!(err, "", "{err}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![uv_call(false, "services/worker")]
    );
}

fn refresh_call(argv: &[&str]) -> Vec<String> {
    let words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
    let invocation = dx_plan::args::parse(&words).expect("parse");
    root_lock::argv(
        &dx_process::BazelHead::default().with_startup(invocation.bazel_startup_options),
    )
}

fn locked_harness() -> Harness {
    let harness = consumer_harness("refresh", UV_MODULE, true);
    harness.write_source("MODULE.bazel.lock", "{}\n");
    harness
}

#[test]
fn consumer_update_refreshes_the_root_lock_only_after_an_applied_set() {
    let refresh = refresh_call(&["update", "--apply"]);
    let cases: [(&[&str], Option<Vec<String>>); 3] = [
        (&["update", "--apply"], Some(refresh.clone())),
        (&["update"], None),
        (&["update", "--apply", "--offline"], None),
    ];
    for (argv, want) in cases {
        let runner = ScriptRunner::new(&[]);
        let harness = locked_harness();
        let (code, out, err) = run_with(argv, &runner, &harness);
        let calls = runner.calls.borrow();
        let refreshed = calls.iter().filter(|call| **call == refresh).count();
        assert_eq!(
            refreshed,
            usize::from(want.is_some()),
            "{argv:?} {out}{err}"
        );
        if want.is_some() {
            assert_eq!(calls.last(), want.as_ref(), "{argv:?}");
            assert_eq!(code, 0i32, "{argv:?} {out}{err}");
        }
    }
    let runner = ScriptRunner::new(&[
        ("consumer-uv:apps/frontend", Some(1i32)),
        ("consumer-uv:services/worker", Some(1i32)),
    ]);
    let (code, out, err) = run_with(&["update", "--apply"], &runner, &locked_harness());
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(!runner.calls.borrow().contains(&refresh), "{out}{err}");
}

#[test]
fn consumer_update_reports_its_sets_when_the_refresh_fails() {
    let refresh = refresh_call(&["update", "--apply"]);
    let key = ScriptRunner::key_for(&refresh);
    for output in ["text", "json"] {
        let runner = ScriptRunner::new(&[(&key, Some(3i32))]);
        let flag = format!("--output={output}");
        let (code, out, err) = run_with(&["update", "--apply", &flag], &runner, &locked_harness());
        assert_eq!(code, 1i32, "{output}: {out}{err}");
        assert_eq!(runner.calls.borrow().last(), Some(&refresh), "{output}");
        if output == "json" {
            let events = json_events(&out);
            let kinds = event_kinds(&events);
            assert_eq!(
                kinds
                    .iter()
                    .filter(|kind| **kind == "command_finished")
                    .count(),
                1,
                "{kinds:?}"
            );
            assert_eq!(kinds.last().copied(), Some("command_finished"));
            let finished = events.last().expect("events");
            assert_eq!(finished["exit_code"], 1i32);
            let failed = events.iter().find(|event| event["event"] == "error");
            assert_eq!(
                failed.map(|event| &event["correlation"]),
                Some(&serde_json::json!("update:MODULE.bazel.lock"))
            );
            let updated = events
                .iter()
                .filter(|event| event["correlation"] == "update:deps-worker")
                .count();
            assert_eq!(updated, 1, "{kinds:?}");
        }
    }
}

#[test]
fn consumer_scopes_resolve_to_their_owning_sets() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) = run_consumer(&["update", "apps/frontend/app/main.py"], &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(runner.calls.borrow().len(), 1);
    assert!(runner.calls.borrow()[0].contains(&"apps/frontend".to_owned()));
    let runner_8 = ScriptRunner::new(&[]);
    let (code_24, out_6, err_24, _) = run_consumer(&["update", "//..."], &runner_8);
    assert_eq!(code_24, 0i32, "{out_6}{err_24}");
    assert_eq!(runner_8.calls.borrow().len(), 2);
    let runner_7 = ScriptRunner::new(&[]);
    let (code_23, out_5, err_23, _) = run_consumer(&["update", "//services/worker/..."], &runner_7);
    assert_eq!(code_23, 0i32, "{out_5}{err_23}");
    assert_eq!(runner_7.calls.borrow().len(), 1);
    assert!(runner_7.calls.borrow()[0].contains(&"services/worker".to_owned()));
}

#[test]
fn consumer_unknown_and_unowned_selectors_fail_closed() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, err, _) = run_consumer(&["update", "--apply", "cargo"], &runner);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("unknown dependency set or scope"), "{err}");
    let runner_6 = ScriptRunner::new(&[]);
    let (code_22, _, err_22, _) =
        run_consumer(&["update", "--apply", "docs/cli/README.md"], &runner_6);
    assert_eq!(code_22, 2i32, "{err_22}");
    assert!(err_22.contains("no owning dependency set"), "{err_22}");
    assert_eq!(runner_6.calls.borrow().len(), 0);
}

#[test]
fn consumer_selective_package_is_unsupported_without_launch() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, err, _) = run_consumer(&["update", "--apply", "deps-frontend:anyio"], &runner);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update_set_unsupported"), "{err}");
    assert!(err.contains("deps-frontend"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_missing_lock_fails_check_without_launch() {
    let harness = consumer_harness("missing-lock", UV_MODULE, false);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "deps-worker"], &runner, &harness);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("services/worker/uv.lock"), "{err}");
    assert!(err.contains("is missing"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_check_leaves_the_workspace_untouched() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, _, harness) = run_consumer(&["update"], &runner);
    assert_eq!(code, 0i32);
    assert_eq!(
        fs::read(harness.workspace.join("apps/frontend/uv.lock")).expect("lock"),
        UV_LOCK.as_bytes()
    );
    assert_eq!(
        fs::read(harness.workspace.join("apps/frontend/pyproject.toml")).expect("manifest"),
        PYPROJECT.as_bytes()
    );
    assert_eq!(
        fs::read(harness.workspace.join("MODULE.bazel")).expect("module"),
        UV_MODULE.as_bytes()
    );
}

#[test]
fn consumer_offline_update_needs_network() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, err, _) =
        run_consumer(&["update", "--apply", "--offline", "deps-worker"], &runner);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_frozen_update_locks_resolution() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, err, _) =
        run_consumer(&["update", "--apply", "--frozen", "deps-worker"], &runner);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    assert!(!err.contains("offline_required"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
    let runner_5 = ScriptRunner::new(&[]);
    let (code_21, out, err_21, _) = run_consumer(&["update", "--frozen", "deps-worker"], &runner_5);
    assert_eq!(code_21, 0i32, "{out}{err_21}");
    assert!(
        out.contains("deps-worker lockfile current (services/worker/uv.lock)"),
        "{out}{err_21}"
    );
}

#[test]
fn consumer_invalid_config_fails_before_any_backend() {
    let harness = consumer_harness(
        "invalid",
        "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"deps\")\n",
        true,
    );
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("uv.project"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_json_check_reports_per_set_correlations() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) = run_consumer(&["update", "--output=json"], &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started");
    assert_eq!(kinds[kinds.len() - 1], "command_finished");
    let correlations: Vec<&str> = events
        .iter()
        .filter_map(|event| event["correlation"].as_str())
        .collect();
    for set in ["update:deps-frontend", "update:deps-worker"] {
        assert!(correlations.contains(&set), "{set}: {out}");
    }
}
