use super::test_support::Harness;
use super::test_support::{event_kinds, json_events};
use super::update_live::{Launch, ScriptRunner, fake_pinned};
use dx_plan::plan;
use dx_plan::resolve::QueryResult;
use dx_plan::slots;
use dx_plan::slots::Gate;
use dx_plan::slots::SLOT_ENV_VAR;
use dx_process::root_lock;
use dx_update::backend;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

fn uv_call(check: bool, dir: &str) -> Vec<String> {
    let mut argv = vec![fake_pinned("uv"), "lock".to_owned()];
    if check {
        argv.push("--check".to_owned());
    }
    for word in [
        "--directory",
        dir,
        "--no-config",
        "--no-cache",
        "--no-python-downloads",
        "--python",
    ] {
        argv.push(word.to_owned());
    }
    argv.push(fake_pinned("python3"));
    argv
}

const UV_MODULE: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"deps\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\nuv.project(hub_name = \"deps\", pyproject = \"//services/worker:pyproject.toml\", lock = \"//services/worker:uv.lock\")\n";

const PYPROJECT: &str = r#"
[project]
name = "project"
version = "0.1.0"
requires-python = ">=3.9"
dependencies = ["anyio>=4"]
"#;

const UV_LOCK: &str = r#"
version = 1
requires-python = ">=3.9"

[[package]]
name = "anyio"
version = "4.0.0"
source = { registry = "https://pypi.org/simple" }
"#;

fn consumer_harness(name: &str, module: &str, with_locks: bool) -> Harness {
    use core::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let harness = Harness::new(&format!("update-consumer-{name}-{id}"));
    harness.write_source("MODULE.bazel", module);
    harness.write_source("apps/frontend/pyproject.toml", PYPROJECT);
    harness.write_source("services/worker/pyproject.toml", PYPROJECT);
    if with_locks {
        harness.write_source("apps/frontend/uv.lock", UV_LOCK);
        harness.write_source("services/worker/uv.lock", UV_LOCK);
    }
    harness
}

fn run_with(argv: &[&str], runner: &ScriptRunner, harness: &Harness) -> (i32, String, String) {
    let words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
    let invocation = dx_plan::args::parse(&words).expect("parse");
    harness.execute_with(&invocation, runner)
}

fn run_consumer(argv: &[&str], runner: &ScriptRunner) -> (i32, String, String, Harness) {
    let harness = consumer_harness("sets", UV_MODULE, true);
    let (code, out, err) = run_with(argv, runner, &harness);
    (code, out, err, harness)
}

#[test]
fn consumer_bare_check_runs_configured_sets_and_no_phantoms() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) = run_consumer(&["update"], &runner);
    assert_eq!(code, 0_i32, "{out}{err}");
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
            env.iter().all(|(key, _)| cfg!(windows)
                && ["SYSTEMROOT", "TEMP", "TMP", "USERPROFILE"].contains(&key.as_str())),
            "{env:?}"
        );
    }
}

#[test]
fn consumer_without_pinned_uv_is_unavailable_and_never_clean() {
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let (code, out, err, _) = run_consumer(&["update"], &runner);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(err.contains("backend_unavailable"), "{err}");
    assert!(err.contains("DX_UV_BIN"), "{err}");
    assert!(err.contains("PATH is never searched"), "{err}");
    assert!(!out.contains("lockfile current"), "{out}");
    assert!(runner.calls.borrow().is_empty());
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let (code_29, out_11, err_29, _) = run_consumer(&["update", "--apply", "deps-worker"], &runner);
    assert_eq!(code_29, 1_i32, "{out_11}{err_29}");
    assert!(err_29.contains("backend_unavailable"), "{err_29}");
    assert!(!out_11.contains("updated deps-worker"), "{out_11}");
    assert!(runner.calls.borrow().is_empty());
}

fn script_resolution(harness: &Harness, base: &Path, rel: &str) {
    let file = base.join(rel);
    fs::create_dir_all(file.parent().expect("parent")).expect("dir");
    fs::write(&file, b"").expect("tool");
    harness
        .query
        .outputs
        .borrow_mut()
        .push(QueryResult {
            code: Some(0_i32),
            stdout: format!("{rel}\n").into_bytes(),
            stderr: Vec::new(),
        });
    harness.query.script_info(&base.to_string_lossy());
}

#[test]
fn consumer_unset_uv_resolves_through_bazel_once_for_every_set() {
    let base = super::test_support::temp_dir("uv-fallback");
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let harness = consumer_harness("fallback", UV_MODULE, true);
    script_resolution(&harness, base.path(), "external/x/uv");
    script_resolution(&harness, base.path(), "external/x/python3");
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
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
    let base = super::test_support::temp_dir("uv-offline");
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let harness = consumer_harness("offline", UV_MODULE, true);
    script_resolution(&harness, base.path(), "external/x/uv");
    script_resolution(&harness, base.path(), "external/x/python3");
    let (code, out, err) = run_with(&["update", "--offline"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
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
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(err.contains("backend_unavailable"), "{err}");
    assert!(err.contains("DX_UV_BIN"), "{err}");
    assert!(err.contains("PATH is never searched"), "{err}");
    assert!(err.contains("no such repository"), "{err}");
    assert_eq!(harness.query.calls.borrow().len(), 1);
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn consumer_resolved_uv_with_the_wrong_version_is_rejected() {
    let base = super::test_support::temp_dir("uv-wrong-version");
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    runner.version = Some("uv 0.1.0".to_owned());
    let harness = consumer_harness("wrong-version", UV_MODULE, true);
    script_resolution(&harness, base.path(), "external/x/uv");
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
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
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(out.contains("\"code\":\"backend_unavailable\""), "{out}");
    assert!(!out.contains("\"code\":\"update_failed\""), "{out}");
    for args in [&["update"][..], &["update", "--apply", "deps-worker"][..]] {
        let mut runner = ScriptRunner::new(&[]);
        runner.pinned = false;
        let (code_28, out_10, err_28, _) = run_consumer(args, &runner);
        assert_eq!(code_28, 1_i32, "{out_10}{err_28}");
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
        assert_eq!(code, 1_i32, "{out}{err}");
        assert!(err.contains("backend_unavailable"), "{err}");
        assert!(err.contains("uv 0.13.7"), "{err}");
        assert!(!out.contains("lockfile current"), "{out}");
        assert!(runner.calls.borrow().is_empty());
    }
}

#[test]
fn consumer_failed_uv_fails_its_set_and_keeps_the_others() {
    let runner = ScriptRunner::new(&[("consumer-uv:apps/frontend", Some(1_i32))]);
    let (code, out, err, _) = run_consumer(&["update"], &runner);
    assert_eq!(code, 1_i32, "{out}{err}");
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
    let (code_27, out_9, err_27, _) = run_consumer(&["update", "--apply", "deps-worker"], &runner_10);
    assert_eq!(code_27, 1_i32, "{out_9}{err_27}");
    assert!(
        err_27.contains("failed to update deps-worker: updater terminated by signal"),
        "{err_27}"
    );
    let mut runner_10 = ScriptRunner::new(&[]);
    runner_10.io_error = true;
    let (code_26, out_8, err_26, _) = run_consumer(&["update", "deps-worker"], &runner_10);
    assert_eq!(code_26, 1_i32, "{out_8}{err_26}");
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
    assert_eq!(code, 1_i32, "{out}{err}");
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
    let (code_25, out_7, err_25) = run_with(&["update", "--apply", "deps-worker"], &runner_9, &harness_2);
    assert_eq!(code_25, 1_i32, "{out_7}{err_25}");
    assert!(err_25.contains("update_set_unsupported"), "{err_25}");
    assert!(err_25.contains("[tool.uv] index-url"), "{err_25}");
    assert!(runner_9.calls.borrow().is_empty());
}

#[test]
fn consumer_partial_update_restores_its_own_locks() {
    let runner = ScriptRunner::new(&[("consumer-uv:services/worker", Some(1_i32))]);
    let (code, out, err, _) = run_consumer(&["update", "--apply"], &runner);
    assert_eq!(code, 1_i32, "{out}{err}");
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
    assert_eq!(code, 0_i32, "{out}{err}");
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
    root_lock::argv(&invocation.bazel_head())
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
            assert_eq!(code, 0_i32, "{argv:?} {out}{err}");
        }
    }
    let runner = ScriptRunner::new(&[
        ("consumer-uv:apps/frontend", Some(1_i32)),
        ("consumer-uv:services/worker", Some(1_i32)),
    ]);
    let (code, out, err) = run_with(&["update", "--apply"], &runner, &locked_harness());
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(!runner.calls.borrow().contains(&refresh), "{out}{err}");
}

#[test]
fn consumer_update_reports_its_sets_when_the_refresh_fails() {
    let refresh = refresh_call(&["update", "--apply"]);
    let key = ScriptRunner::key_for(&refresh);
    for output in ["text", "json"] {
        let runner = ScriptRunner::new(&[(&key, Some(3_i32))]);
        let flag = format!("--output={output}");
        let (code, out, err) = run_with(&["update", "--apply", &flag], &runner, &locked_harness());
        assert_eq!(code, 1_i32, "{output}: {out}{err}");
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
            assert_eq!(finished["exit_code"], 1_i32);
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
    assert_eq!(code, 0_i32, "{out}{err}");
    assert_eq!(runner.calls.borrow().len(), 1);
    assert!(runner.calls.borrow()[0].contains(&"apps/frontend".to_owned()));
    let runner_8 = ScriptRunner::new(&[]);
    let (code_24, out_6, err_24, _) = run_consumer(&["update", "//..."], &runner_8);
    assert_eq!(code_24, 0_i32, "{out_6}{err_24}");
    assert_eq!(runner_8.calls.borrow().len(), 2);
    let runner_7 = ScriptRunner::new(&[]);
    let (code_23, out_5, err_23, _) = run_consumer(&["update", "//services/worker/..."], &runner_7);
    assert_eq!(code_23, 0_i32, "{out_5}{err_23}");
    assert_eq!(runner_7.calls.borrow().len(), 1);
    assert!(runner_7.calls.borrow()[0].contains(&"services/worker".to_owned()));
}

#[test]
fn consumer_unknown_and_unowned_selectors_fail_closed() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, err, _) = run_consumer(&["update", "--apply", "cargo"], &runner);
    assert_eq!(code, 2_i32, "{err}");
    assert!(err.contains("unknown dependency set or scope"), "{err}");
    let runner_6 = ScriptRunner::new(&[]);
    let (code_22, _, err_22, _) = run_consumer(&["update", "--apply", "docs/cli/README.md"], &runner_6);
    assert_eq!(code_22, 2_i32, "{err_22}");
    assert!(err_22.contains("no owning dependency set"), "{err_22}");
    assert_eq!(runner_6.calls.borrow().len(), 0);
}

#[test]
fn consumer_selective_package_is_unsupported_without_launch() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, err, _) = run_consumer(&["update", "--apply", "deps-frontend:anyio"], &runner);
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("update_set_unsupported"), "{err}");
    assert!(err.contains("deps-frontend"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_missing_lock_fails_check_without_launch() {
    let harness = consumer_harness("missing-lock", UV_MODULE, false);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "deps-worker"], &runner, &harness);
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("services/worker/uv.lock"), "{err}");
    assert!(err.contains("is missing"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_check_leaves_the_workspace_untouched() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, _, harness) = run_consumer(&["update"], &runner);
    assert_eq!(code, 0_i32);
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
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_frozen_update_locks_resolution() {
    let runner = ScriptRunner::new(&[]);
    let (code, _, err, _) =
        run_consumer(&["update", "--apply", "--frozen", "deps-worker"], &runner);
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    assert!(!err.contains("offline_required"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
    let runner_5 = ScriptRunner::new(&[]);
    let (code_21, out, err_21, _) = run_consumer(&["update", "--frozen", "deps-worker"], &runner_5);
    assert_eq!(code_21, 0_i32, "{out}{err_21}");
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
    assert_eq!(code, 2_i32, "{err}");
    assert!(err.contains("uv.project"), "{err}");
    assert_eq!(runner.calls.borrow().len(), 0);
}

#[test]
fn consumer_json_check_reports_per_set_correlations() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) = run_consumer(&["update", "--output=json"], &runner);
    assert_eq!(code, 0_i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started");
    assert_eq!(kinds[kinds.len() - 1], "command_finished");
    assert!(
        out.contains("\"correlation\":\"update:deps-frontend\""),
        "{out}"
    );
    assert!(
        out.contains("\"correlation\":\"update:deps-worker\""),
        "{out}"
    );
}

const MIXED_MODULE: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"deps\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"jobs\", pnpm_lock = \"//consumer-npm/jobs:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//consumer-npm/web:pnpm-lock.yaml\")\n";

const PACKAGE_JSON: &str = "{\n  \"name\": \"app\",\n  \"version\": \"1.0.0\"\n}\n";

const PNPM_LOCK: &str = "lockfileVersion: '9.0'\n\nimporters:\n\n  .: {}\n";

fn mixed_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, MIXED_MODULE, true);
    for dir in ["consumer-npm/jobs", "consumer-npm/web"] {
        harness.write_source(&format!("{dir}/package.json"), PACKAGE_JSON);
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), PNPM_LOCK);
    }
    harness
}

fn npm_env() -> Vec<(String, String)> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    vec![
        ("npm_config_globalconfig".to_owned(), null.to_owned()),
        ("npm_config_userconfig".to_owned(), null.to_owned()),
    ]
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test compares against the backend argv"
)]
fn npm_call(
    harness: &Harness,
    startup: &[String],
    offline: bool,
    dir: &str,
    command: &[&str],
) -> Vec<String> {
    let mut argv = dx_process::startup_argv(startup);
    argv.push("run".to_owned());
    argv.extend(dx_process::build_verb_options(
        "run",
        &["--config=dx_build_dev".to_owned()],
    ));
    argv.push("--config=dx_build_dev".to_owned());
    argv.extend(plan::shared_settings("run"));
    if offline {
        argv.push("--repository_disable_download".to_owned());
    }
    for word in ["@pnpm//:pnpm", "--", "--dir"] {
        argv.push(word.to_owned());
    }
    argv.push(harness.workspace.join(dir).to_string_lossy().into_owned());
    argv.extend(command.iter().map(|word| (*word).to_owned()));
    argv
}

fn npm_check(harness: &Harness, dir: &str) -> Vec<String> {
    npm_call(
        harness,
        &[],
        false,
        dir,
        &["install", "--lockfile-only", "--frozen-lockfile"],
    )
}

fn read_bytes(harness: &Harness, rel: &str) -> Vec<u8> {
    fs::read(harness.workspace.join(rel)).unwrap_or_else(|error| panic!("{rel}: {error}"))
}

#[test]
fn consumer_mixed_check_runs_uv_hermetic_and_npm_through_bazel() {
    let harness = mixed_harness("mixed-check");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(
        out.contains("jobs lockfile current (consumer-npm/jobs/pnpm-lock.yaml)"),
        "{out}"
    );
    assert!(
        out.contains("web lockfile current (consumer-npm/web/pnpm-lock.yaml)"),
        "{out}"
    );
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 3);
    assert_eq!(launches[0].argv, uv_call(true, "apps/frontend"));
    assert!(launches[0].hermetic);
    assert_eq!(
        launches[1..],
        [
            Launch {
                argv: npm_check(&harness, "consumer-npm/jobs"),
                cwd: harness.workspace.clone(),
                env: npm_env(),
                hermetic: false,
            },
            Launch {
                argv: npm_check(&harness, "consumer-npm/web"),
                cwd: harness.workspace.clone(),
                env: npm_env(),
                hermetic: false,
            },
        ]
    );
    drop(launches);
    for rel in [
        "consumer-npm/jobs/pnpm-lock.yaml",
        "consumer-npm/web/pnpm-lock.yaml",
    ] {
        assert_eq!(read_bytes(&harness, rel), PNPM_LOCK.as_bytes(), "{rel}");
    }
    assert!(
        !harness
            .workspace
            .join("consumer-npm/web/node_modules")
            .exists()
    );
}

#[test]
fn consumer_npm_apply_runs_one_set_and_leaves_the_others() {
    let harness = mixed_harness("npm-apply");
    let before: Vec<Vec<u8>> = [
        "consumer-npm/jobs/package.json",
        "consumer-npm/jobs/pnpm-lock.yaml",
        "apps/frontend/uv.lock",
    ]
    .iter()
    .map(|rel| read_bytes(&harness, rel))
    .collect();
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "web"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(
        out.contains("updated web (consumer-npm/web/pnpm-lock.yaml)"),
        "{out}"
    );
    assert_eq!(
        *runner.launches.borrow(),
        vec![Launch {
            argv: npm_call(
                &harness,
                &[],
                false,
                "consumer-npm/web",
                &["install", "--lockfile-only"]
            ),
            cwd: harness.workspace.clone(),
            env: npm_env(),
            hermetic: false,
        }]
    );
    let after: Vec<Vec<u8>> = [
        "consumer-npm/jobs/package.json",
        "consumer-npm/jobs/pnpm-lock.yaml",
        "apps/frontend/uv.lock",
    ]
    .iter()
    .map(|rel| read_bytes(&harness, rel))
    .collect();
    assert_eq!(before, after);
    let runner_4 = ScriptRunner::new(&[]);
    let (code_20, out_4, err_20) = run_with(
        &["update", "--apply", "web:@types/node", "web:react"],
        &runner_4,
        &harness,
    );
    assert_eq!(code_20, 0_i32, "{out_4}{err_20}");
    assert!(
        out_4.contains("updated web:@types/node, web:react (consumer-npm/web/pnpm-lock.yaml)"),
        "{out_4}"
    );
    assert_eq!(
        *runner_4.calls.borrow(),
        vec![npm_call(
            &harness,
            &[],
            false,
            "consumer-npm/web",
            &["update", "@types/node", "react", "--lockfile-only"]
        )]
    );
}

#[test]
fn consumer_npm_startup_options_and_offline_check_reach_the_bazel_run() {
    let harness = mixed_harness("npm-startup");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &[
            "update",
            "--offline",
            "--bazel-startup-option=--output_base=/tmp/npm-ob",
            "web",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 0_i32, "{out}{err}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![npm_call(
            &harness,
            &["--output_base=/tmp/npm-ob".to_owned()],
            true,
            "consumer-npm/web",
            &[
                "install",
                "--lockfile-only",
                "--frozen-lockfile",
                "--offline"
            ]
        )]
    );
}

#[test]
fn consumer_npm_bazel_run_sees_the_held_slot() {
    let harness = mixed_harness("npm-slot");
    let scratch = dx_test_scratch::scratch("dx-update-consumer-slot-").unwrap();
    let gate = Gate::new(scratch.path().join("slots"), 1, "me".to_owned(), false);
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = slots::with_gate(Some(gate), || {
        run_with(&["update", "web"], &runner, &harness)
    });
    assert_eq!(code, 0_i32, "{out}{err}");
    let marked = (SLOT_ENV_VAR.to_owned(), "1".to_owned());
    let launches = runner.launches.borrow();
    assert!(!launches.is_empty());
    for launch in launches.iter() {
        assert!(launch.env.contains(&marked), "{launch:?}");
    }
}

#[test]
fn consumer_npm_failures_stay_with_their_own_set() {
    let harness = mixed_harness("npm-fail");
    let runner = ScriptRunner::new(&[("consumer-npm:web", Some(1_i32))]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        err.contains("failed to check web: updater exited 1"),
        "{err}"
    );
    assert!(!out.contains("web lockfile current"), "{out}");
    assert!(
        out.contains("jobs lockfile current (consumer-npm/jobs/pnpm-lock.yaml)"),
        "{out}"
    );
    assert!(
        out.contains("deps-frontend lockfile current (apps/frontend/uv.lock)"),
        "{out}"
    );
    assert_eq!(runner.calls.borrow().len(), 3);
}

#[test]
fn consumer_npm_refusals_never_launch_pnpm() {
    let harness = mixed_harness("npm-refuse");
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--apply", "--frozen", "web"], &runner, &harness);
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    let (code_19, _, err_19) = run_with(
        &["update", "--apply", "--offline", "web"],
        &runner,
        &harness,
    );
    assert_eq!(code_19, 1_i32, "{err_19}");
    assert!(err_19.contains("offline_required"), "{err_19}");
    let (code_18, _, err_18) = run_with(&["update", "web:react"], &runner, &harness);
    assert_eq!(code_18, 1_i32, "{err_18}");
    assert!(err_18.contains("update_set_unsupported"), "{err_18}");
    let (code_17, _, err_17) = run_with(&["update", "--apply", "web:React"], &runner, &harness);
    assert_eq!(code_17, 2_i32, "{err_17}");
    assert!(
        err_17.contains("invalid package \"React\" for set web"),
        "{err_17}"
    );
    assert!(runner.calls.borrow().is_empty());
    fs::remove_file(harness.workspace.join("consumer-npm/web/pnpm-lock.yaml"))
        .expect("drop lock");
    let (code_16, out, err_16) = run_with(&["update"], &runner, &harness);
    assert_eq!(code_16, 1_i32, "{out}{err_16}");
    assert!(err_16.contains("consumer-npm/web/pnpm-lock.yaml"), "{err_16}");
    assert!(err_16.contains("is missing"), "{err_16}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![
            uv_call(true, "apps/frontend"),
            npm_check(&harness, "consumer-npm/jobs")
        ]
    );
}

#[test]
fn consumer_npm_parent_pnpm_workspace_is_unsupported() {
    let harness = mixed_harness("npm-parent");
    harness.write_source("consumer-npm/pnpm-workspace.yaml", "packages: [\"*\"]\n");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "web"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(err.contains("update_set_unsupported"), "{err}");
    assert!(
        err.contains("consumer-npm/pnpm-workspace.yaml makes pnpm write the parent workspace lock"),
        "{err}"
    );
    assert!(runner.calls.borrow().is_empty());
}

const RUBY_MODULE: &str = "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//apps/rb:ruby.lock.json\")\n";

const RUBY_FILES: [(&str, &str); 3] = [
    (
        "apps/rb/Gemfile",
        "source \"https://rubygems.org\"\ngem \"rspec-core\"\n",
    ),
    (
        "apps/rb/Gemfile.lock",
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec-core (3.13.0)\n",
    ),
    (
        "apps/rb/ruby.lock.json",
        "{\"ecosystem\": \"ruby\", \"packages\": []}\n",
    ),
];

const RUBY_RESOLVER: &str = "@rules_dx//ruby/private/tools/lock";

fn ruby_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, RUBY_MODULE, true);
    for (rel, text) in RUBY_FILES {
        harness.write_source(rel, text);
    }
    harness
}

fn assert_ruby_files_unchanged(harness: &Harness) {
    for (rel, text) in RUBY_FILES {
        assert_eq!(read_bytes(harness, rel), text.as_bytes(), "{rel}");
    }
}

fn resolver_tail(argv: &[String]) -> Vec<String> {
    let at = argv
        .iter()
        .position(|arg| arg == RUBY_RESOLVER)
        .unwrap_or_else(|| panic!("no ruby resolver in {argv:?}"));
    argv[at + 1..]
        .iter()
        .filter(|arg| !Path::new(arg).is_absolute())
        .cloned()
        .collect()
}

#[test]
fn consumer_ruby_check_runs_the_lock_step_in_check_mode() {
    let harness = ruby_harness("ruby-check");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "gems"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(
        resolver_tail(&launches[0].argv),
        strings_of(&["--", "--dir", "--check"])
    );
    assert_ruby_files_unchanged(&harness);
}

#[test]
fn consumer_ruby_apply_runs_the_lock_step_and_upgrades_named_gems() {
    for (selector, tail) in [
        ("gems", vec!["--", "--dir"]),
        (
            "gems:rspec-core",
            vec!["--", "--dir", "--upgrade", "rspec-core"],
        ),
    ] {
        let harness = ruby_harness("ruby-apply");
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&["update", "--apply", selector], &runner, &harness);
        assert_eq!(code, 0_i32, "{selector}: {out}{err}");
        let launches = runner.launches.borrow();
        assert_eq!(launches.len(), 1, "{launches:?}");
        assert_eq!(resolver_tail(&launches[0].argv), strings_of(&tail));
        assert!(!out.contains("pins are manual"), "{out}");
    }
}

#[test]
fn consumer_ruby_refusals_launch_nothing() {
    let harness = ruby_harness("ruby-refuse");
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--offline", "gems"], &runner, &harness);
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_15, _, err_15) = run_with(
        &["update", "--apply", "--frozen", "gems"],
        &runner,
        &harness,
    );
    assert_eq!(code_15, 1_i32, "{err_15}");
    assert!(runner.launches.borrow().is_empty());
    assert_ruby_files_unchanged(&harness);
}

const CARGO_MANIFEST: &str =
    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n";

const CARGO_LOCK: &str = "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.200\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

const CARGO_FILES: [&str; 6] = [
    "consumer-rs/crates/Cargo.toml",
    "consumer-rs/crates/Cargo.lock",
    "consumer-rs/crates/cargo-bazel-lock.json",
    "consumer-rs/tools/Cargo.toml",
    "consumer-rs/tools/Cargo.lock",
    "consumer-rs/tools/cargo-bazel-lock.json",
];

const CARGO_MODULE: &str = "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lockfile = \"//consumer-rs/crates:Cargo.lock\", lockfile = \"//consumer-rs/crates:cargo-bazel-lock.json\", manifests = [\"//consumer-rs/crates:Cargo.toml\"])\ncrate.from_cargo(name = \"tool_crates\", cargo_lockfile = \"//consumer-rs/tools:Cargo.lock\", lockfile = \"//consumer-rs/tools:cargo-bazel-lock.json\", manifests = [\"//consumer-rs/tools:Cargo.toml\"])\nuse_repo(crate, \"crates\", \"tool_crates\")\n";

fn cargo_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &format!("{MIXED_MODULE}{CARGO_MODULE}"), true);
    for dir in ["consumer-npm/jobs", "consumer-npm/web"] {
        harness.write_source(&format!("{dir}/package.json"), PACKAGE_JSON);
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), PNPM_LOCK);
    }
    for dir in ["consumer-rs/crates", "consumer-rs/tools"] {
        harness.write_source(&format!("{dir}/Cargo.toml"), CARGO_MANIFEST);
        harness.write_source(&format!("{dir}/Cargo.lock"), CARGO_LOCK);
        harness.write_source(&format!("{dir}/cargo-bazel-lock.json"), "{}\n");
    }
    harness
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test compares against the backend argv"
)]
fn cargo_call(startup: &[String], offline: bool, repository: &str) -> Vec<String> {
    let mut argv = dx_process::startup_argv(startup);
    argv.push("fetch".to_owned());
    argv.extend(dx_process::build_verb_options(
        "fetch",
        &["--config=dx_build_dev".to_owned()],
    ));
    argv.push("--config=dx_build_dev".to_owned());
    if offline {
        argv.push("--repository_disable_download".to_owned());
    }
    argv.push(format!("--repo=@{repository}"));
    argv
}

fn cargo_env(repin: &str, repository: &str) -> Vec<(String, String)> {
    backend::cargo_env(repin, repository)
}

fn cargo_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    CARGO_FILES
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

#[test]
fn consumer_mixed_check_runs_uv_npm_and_cargo_each_their_own_way() {
    let harness = cargo_harness("cargo-check");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(
        out.contains("crates lockfile current (consumer-rs/crates/Cargo.lock, consumer-rs/crates/cargo-bazel-lock.json)"),
        "{out}"
    );
    assert!(
        out.contains("web lockfile current (consumer-npm/web/pnpm-lock.yaml)"),
        "{out}"
    );
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 5, "{launches:?}");
    assert_eq!(launches[1].argv, uv_call(true, "apps/frontend"));
    assert!(launches[1].hermetic);
    assert_eq!(
        launches[0],
        Launch {
            argv: cargo_call(&[], false, "crates"),
            cwd: harness.workspace.clone(),
            env: cargo_env("false", "crates"),
            hermetic: false,
        }
    );
    assert_eq!(launches[2].argv, npm_check(&harness, "consumer-npm/jobs"));
    assert_eq!(launches[2].env, npm_env());
    assert_eq!(
        launches[3],
        Launch {
            argv: cargo_call(&[], false, "tool_crates"),
            cwd: harness.workspace.clone(),
            env: cargo_env("false", "tool_crates"),
            hermetic: false,
        }
    );
    assert_eq!(launches[4].argv, npm_check(&harness, "consumer-npm/web"));
}

#[test]
fn consumer_cargo_apply_repins_one_set_and_leaves_the_others() {
    let harness = cargo_harness("cargo-apply");
    let others = [
        "consumer-rs/tools/Cargo.lock",
        "consumer-rs/tools/cargo-bazel-lock.json",
        "consumer-npm/web/pnpm-lock.yaml",
        "apps/frontend/uv.lock",
    ];
    let before: Vec<Vec<u8>> = others.iter().map(|rel| read_bytes(&harness, rel)).collect();
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "crates"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(
        out.contains("updated crates (consumer-rs/crates/Cargo.lock, consumer-rs/crates/cargo-bazel-lock.json)"),
        "{out}"
    );
    assert_eq!(
        *runner.launches.borrow(),
        vec![Launch {
            argv: cargo_call(&[], false, "crates"),
            cwd: harness.workspace.clone(),
            env: cargo_env("workspace", "crates"),
            hermetic: false,
        }]
    );
    let after: Vec<Vec<u8>> = others.iter().map(|rel| read_bytes(&harness, rel)).collect();
    assert_eq!(before, after);
}

#[test]
fn consumer_cargo_apply_package_repins_one_crate() {
    let harness = cargo_harness("cargo-apply-package");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "crates:serde"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(
        out.contains("updated crates:serde (consumer-rs/crates/Cargo.lock, consumer-rs/crates/cargo-bazel-lock.json)"),
        "{out}"
    );
    assert_eq!(
        *runner.launches.borrow(),
        vec![Launch {
            argv: cargo_call(&[], false, "crates"),
            cwd: harness.workspace.clone(),
            env: cargo_env("serde", "crates"),
            hermetic: false,
        }]
    );
}

#[test]
fn consumer_cargo_package_and_full_sets_in_one_run() {
    let harness = cargo_harness("cargo-package-and-full");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "crates:serde", "tool_crates"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0_i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 2);
    assert_eq!(launches[0].argv, cargo_call(&[], false, "crates"));
    assert_eq!(launches[0].env, cargo_env("serde", "crates"));
    assert_eq!(launches[1].argv, cargo_call(&[], false, "tool_crates"));
    assert_eq!(launches[1].env, cargo_env("workspace", "tool_crates"));
}

#[test]
fn consumer_cargo_package_failure_stays_with_its_own_set() {
    let harness = cargo_harness("cargo-package-fail");
    let runner = ScriptRunner::new(&[("consumer-cargo:crates", Some(1_i32))]);
    let (code, out, err) = run_with(
        &["update", "--apply", "crates:serde", "tool_crates"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(err.contains("updater exited 1"), "{err}");
    assert!(out.contains("updated tool_crates"), "{out}");
    assert_eq!(runner.calls.borrow().len(), 2);
}

#[test]
fn consumer_cargo_failure_stays_with_its_own_set() {
    let harness = cargo_harness("cargo-fail");
    let runner = ScriptRunner::new(&[("consumer-cargo:tool_crates", Some(1_i32))]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        err.contains("failed to check tool_crates: updater exited 1"),
        "{err}"
    );
    assert!(!out.contains("tool_crates lockfile current"), "{out}");
    assert!(out.contains("crates lockfile current"), "{out}");
    assert!(out.contains("web lockfile current"), "{out}");
    assert_eq!(runner.calls.borrow().len(), 5);
}

#[test]
fn consumer_cargo_refusals_never_launch_bazel() {
    let harness = cargo_harness("cargo-refuse");
    let before = cargo_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(
        &["update", "--apply", "--frozen", "crates"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    let (code_14, _, err_14) = run_with(
        &["update", "--apply", "--offline", "crates"],
        &runner,
        &harness,
    );
    assert_eq!(code_14, 1_i32, "{err_14}");
    assert!(err_14.contains("offline_required"), "{err_14}");
    let (code_13, out, err_13) = run_with(&["update", "crates:serde"], &runner, &harness);
    assert_eq!(code_13, 1_i32, "{out}{err_13}");
    assert!(err_13.contains("update_set_unsupported"), "{err_13}");
    assert!(err_13.contains("select the set without a package"), "{err_13}");
    let (code_12, _, err_12) = run_with(
        &["update", "--apply", "--frozen", "crates:serde"],
        &runner,
        &harness,
    );
    assert_eq!(code_12, 1_i32, "{err_12}");
    assert!(err_12.contains("frozen_locked"), "{err_12}");
    let (code_11, _, err_11) = run_with(
        &["update", "--apply", "--offline", "crates:serde"],
        &runner,
        &harness,
    );
    assert_eq!(code_11, 1_i32, "{err_11}");
    assert!(err_11.contains("offline_required"), "{err_11}");
    let (code_10, _, err_10) = run_with(
        &["update", "--apply", "crates:serde", "crates:tokio"],
        &runner,
        &harness,
    );
    assert_eq!(code_10, 1_i32, "{err_10}");
    assert!(err_10.contains("update_set_unsupported"), "{err_10}");
    assert!(err_10.contains("one crate per run"), "{err_10}");
    for name in ["off", "all"] {
        let (code_9, _, err_9) = run_with(
            &["update", "--apply", &format!("crates:{name}")],
            &runner,
            &harness,
        );
        assert_eq!(code_9, 1_i32, "{name}: {err_9}");
        assert!(err_9.contains("update_set_unsupported"), "{err_9}");
        assert!(err_9.contains("repin mode"), "{err_9}");
    }
    assert!(runner.calls.borrow().is_empty());
    assert_eq!(cargo_bytes(&harness), before);
}

#[test]
fn consumer_cargo_offline_check_disables_downloads() {
    let harness = cargo_harness("cargo-offline");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &[
            "update",
            "--offline",
            "--bazel-startup-option=--output_base=/tmp/cargo-ob",
            "crates",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 0_i32, "{out}{err}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![cargo_call(
            &["--output_base=/tmp/cargo-ob".to_owned()],
            true,
            "crates"
        )]
    );
}

#[test]
fn consumer_bazel_check_that_writes_fails_and_is_restored() {
    let harness = cargo_harness("cargo-guard");
    let before = cargo_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    runner.writes.borrow_mut().push((
        harness.workspace.join("consumer-rs/crates/Cargo.lock"),
        b"rewritten\n".to_vec(),
    ));
    let (code, out, err) = run_with(&["update", "crates"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        err.contains("failed to check crates: check_wrote: consumer-rs/crates/Cargo.lock (restored); declare `lockfile` in crate.from_cargo"),
        "{err}"
    );
    assert!(!out.contains("crates lockfile current"), "{out}");
    assert_eq!(cargo_bytes(&harness), before);
    let runner_3 = ScriptRunner::new(&[]);
    runner_3.writes.borrow_mut().push((
        harness.workspace.join("consumer-npm/web/pnpm-lock.yaml"),
        b"rewritten\n".to_vec(),
    ));
    let (code_8, out_3, err_8) = run_with(&["update", "web"], &runner_3, &harness);
    assert_eq!(code_8, 1_i32, "{out_3}{err_8}");
    assert!(
        err_8.contains(
            "failed to check web: check_wrote: consumer-npm/web/pnpm-lock.yaml (restored)"
        ),
        "{err_8}"
    );
    assert!(!err_8.contains("crate.from_cargo"), "{err_8}");
    assert_eq!(
        read_bytes(&harness, "consumer-npm/web/pnpm-lock.yaml"),
        PNPM_LOCK.as_bytes()
    );
}

const MAVEN_MODULE: &str = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", lock_file = \"//third_party:maven_install.json\")\nmaven.install(name = \"tool_maven\", lock_file = \"//tools/jvm:tool_install.json\")\nuse_repo(maven, \"maven\", \"tool_maven\")\n";

const MAVEN_LOCK: &str = "{\"__AUTOGENERATED_FILE_DO_NOT_MODIFY_THIS_FILE_MANUALLY\":\"x\",\"__INPUT_ARTIFACTS_HASH\":1,\"__RESOLVED_ARTIFACTS_HASH\":2,\"artifacts\":{}}\n";

const MAVEN_FILES: [&str; 3] = [
    "MODULE.bazel",
    "third_party/maven_install.json",
    "tools/jvm/tool_install.json",
];

fn maven_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &format!("{UV_MODULE}{MAVEN_MODULE}"), true);
    harness.write_source("third_party/maven_install.json", MAVEN_LOCK);
    harness.write_source("tools/jvm/tool_install.json", MAVEN_LOCK);
    harness
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test compares against the backend argv"
)]
fn maven_pin_call(repository: &str) -> Vec<String> {
    let mut argv = dx_process::startup_argv(&[]);
    argv.push("run".to_owned());
    argv.push("--config=dx_build_dev".to_owned());
    argv.push(format!("@{repository}//:pin"));
    argv
}

fn maven_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    MAVEN_FILES
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

#[test]
fn consumer_maven_check_fetches_each_hub_without_repin_env() {
    let harness = maven_harness("maven-check");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "maven", "tool_maven"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(
        out.contains("maven lockfile current (third_party/maven_install.json)"),
        "{out}"
    );
    let launches = runner.launches.borrow();
    assert_eq!(
        *launches,
        vec![
            Launch {
                argv: cargo_call(&[], false, "maven"),
                cwd: harness.workspace.clone(),
                env: Vec::new(),
                hermetic: false,
            },
            Launch {
                argv: cargo_call(&[], false, "tool_maven"),
                cwd: harness.workspace.clone(),
                env: Vec::new(),
                hermetic: false,
            },
        ]
    );
}

#[test]
fn consumer_maven_apply_pins_one_set_and_leaves_the_other_lock() {
    let harness = maven_harness("maven-apply");
    let before = maven_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    runner.writes.borrow_mut().push((
        harness.workspace.join("third_party/maven_install.json"),
        b"{\"pinned\":true}\n".to_vec(),
    ));
    let (code, out, err) = run_with(&["update", "--apply", "maven"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(out.contains("updated maven"), "{out}");
    assert_eq!(
        *runner.launches.borrow(),
        vec![Launch {
            argv: maven_pin_call("maven"),
            cwd: harness.workspace.clone(),
            env: vec![("RULES_JVM_EXTERNAL_REPIN".to_owned(), "1".to_owned())],
            hermetic: false,
        }]
    );
    let after = maven_bytes(&harness);
    assert_eq!(after[0], before[0]);
    assert_ne!(after[1], before[1]);
    assert_eq!(after[2], before[2]);
}

#[test]
fn consumer_maven_refusals_never_launch_bazel() {
    let harness = maven_harness("maven-refusals");
    for argv in [
        vec!["update", "--apply", "maven:com.google.guava:guava"],
        vec!["update", "--apply", "--offline", "maven"],
        vec!["update", "maven:com.google.guava:guava"],
    ] {
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_ne!(code, 0_i32, "{argv:?}: {out}{err}");
        assert!(runner.launches.borrow().is_empty(), "{argv:?}");
    }
    let runner = ScriptRunner::new(&[]);
    let (_, out, err) = run_with(
        &["update", "--apply", "maven:com.google.guava:guava"],
        &runner,
        &harness,
    );
    assert!(
        format!("{out}{err}").contains("maven pins are exact in MODULE.bazel"),
        "{out}{err}"
    );
}

#[test]
fn consumer_maven_check_needs_the_hub_and_a_signed_lock() {
    for (name, rewrite) in [
        ("empty", ("third_party/maven_install.json", "")),
        (
            "v1",
            ("third_party/maven_install.json", "{\"dependency_tree\":{}}"),
        ),
    ] {
        let harness = maven_harness(&format!("maven-unready-{name}"));
        harness.write_source(rewrite.0, rewrite.1);
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&["update", "maven"], &runner, &harness);
        assert_ne!(code, 0_i32, "{name}: {out}{err}");
        assert!(runner.launches.borrow().is_empty(), "{name}");
        assert!(!out.contains("lockfile current"), "{name}: {out}");
        assert!(
            format!("{out}{err}").contains("cannot check maven"),
            "{name}: {out}{err}"
        );
    }
}

#[test]
fn consumer_maven_check_that_writes_is_restored_and_failed() {
    let harness = maven_harness("maven-guard");
    let before = maven_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    runner.writes.borrow_mut().push((
        harness.workspace.join("third_party/maven_install.json"),
        b"rewritten\n".to_vec(),
    ));
    let (code, out, err) = run_with(&["update", "maven"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        err.contains("check_wrote: third_party/maven_install.json (restored)"),
        "{err}"
    );
    assert_eq!(maven_bytes(&harness), before);
}

#[test]
fn consumer_maven_failing_pin_fails_only_its_own_set() {
    let harness = maven_harness("maven-fail");
    let key = ScriptRunner::key_for(&maven_pin_call("maven"));
    let runner = ScriptRunner::new(&[(key.as_str(), Some(1_i32))]);
    let (code, out, err) = run_with(
        &["update", "--apply", "maven", "tool_maven"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        format!("{out}{err}").contains("failed to update maven"),
        "{out}{err}"
    );
    assert!(out.contains("updated tool_maven"), "{out}{err}");
    assert_eq!(runner.launches.borrow().len(), 2);
}

fn stage(runner: &ScriptRunner, files: &[(&str, &str)]) {
    runner.staged_outputs.borrow_mut().extend(
        files
            .iter()
            .map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec())),
    );
}

fn strings_of(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

const HEX_MODULE: &str = "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//third_party/elixir:hex.lock.json\")\n";

fn hex_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, HEX_MODULE, false);
    harness.write_source("third_party/elixir/mix.exs", "defmodule App do\nend\n");
    harness.write_source("third_party/elixir/hex.lock.json", "%{}\n");
    harness
}

#[test]
fn consumer_hex_check_reports_drift_and_apply_writes_only_mix_lock() {
    let harness = hex_harness("hex-apply");
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("hex.lock.json", "%{\"jason\" => 1}\n")]);
    let (code, out, err) = run_with(&["update", "deps"], &runner, &harness);
    assert_ne!(code, 0_i32, "{out}{err}");
    assert_eq!(
        read_bytes(&harness, "third_party/elixir/hex.lock.json"),
        b"%{}\n"
    );

    let runner_2 = ScriptRunner::new(&[]);
    stage(&runner_2, &[("hex.lock.json", "%{\"jason\" => 1}\n")]);
    let (code_7, out_2, err_7) = run_with(&["update", "--apply", "deps"], &runner_2, &harness);
    assert_eq!(code_7, 0_i32, "{out_2}{err_7}");
    assert_eq!(
        read_bytes(&harness, "third_party/elixir/hex.lock.json"),
        b"%{\"jason\" => 1}\n"
    );
    assert_eq!(
        read_bytes(&harness, "third_party/elixir/mix.exs"),
        b"defmodule App do\nend\n"
    );
    let launches = runner_2.launches.borrow();
    assert!(launches[0].argv.iter().any(|arg| arg == "deps.update"));
}

const OPAM_MODULE: &str = "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"ocaml_app\", lock = \"//ocaml/app:opam.lock.json\")\n";

const OPAM_FILE: &str = "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {>= \"0.8.5\"}\n  \"ocaml\" {>= \"5.5\"}\n]\n";

fn opam_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, OPAM_MODULE, false);
    harness.write_source("ocaml/app/ocaml_app.opam", OPAM_FILE);
    harness.write_source(
        "ocaml/app/opam.lock.json",
        r#"{"ecosystem": "opam", "inputs": {"ocaml_app.opam": "00", "ocaml_app.opam.locked": "11"}, "packages": []}"#,
    );
    harness.write_source(
        "ocaml/app/ocaml_app.opam.locked",
        "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {= \"0.8.5\"}\n]\n",
    );
    harness
}

#[test]
fn consumer_opam_edits_the_constraint_and_runs_upgrade_then_lock() {
    let harness = opam_harness("opam-edit");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "ocaml_app:astring", "0.9.0"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0_i32, "{out}{err}");
    assert_eq!(
        read_bytes(&harness, "ocaml/app/ocaml_app.opam"),
        OPAM_FILE.replace("0.8.5", "0.9.0").as_bytes()
    );
    let launches = runner.launches.borrow();
    assert!(
        launches
            .iter()
            .any(|run| run.argv.iter().any(|a| a == "upgrade"))
    );
    assert!(
        launches
            .iter()
            .any(|run| run.argv.iter().any(|a| a == "lock"))
    );
}

#[test]
fn consumer_opam_refuses_an_undeclared_package_and_writes_nothing() {
    let harness = opam_harness("opam-undeclared");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "ocaml_app:lwt", "5.7.0"],
        &runner,
        &harness,
    );
    assert_ne!(code, 0_i32, "{out}{err}");
    assert!(runner.launches.borrow().is_empty());
    assert_eq!(
        read_bytes(&harness, "ocaml/app/ocaml_app.opam"),
        OPAM_FILE.as_bytes()
    );
}

#[test]
fn consumer_hex_offline_needs_network_and_launches_nothing() {
    let harness = hex_harness("hex-offline");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--offline", "deps"], &runner, &harness);
    assert_ne!(code, 0_i32, "{out}{err}");
    assert!(runner.launches.borrow().is_empty());
}

const GO_FILES: [&str; 3] = [
    "MODULE.bazel",
    "third_party/go/go.mod",
    "third_party/go/go.sum",
];

const GO_MOD: &str = "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.7.0\n";

fn go_harness(name: &str) -> Harness {
    let harness = consumer_harness(
        name,
        &format!(
            "{UV_MODULE}go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:go.mod\")\n"
        ),
        true,
    );
    harness.write_source("third_party/go/go.mod", GO_MOD);
    harness.write_source("third_party/go/go.sum", "old\n");
    harness
}

fn go_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    GO_FILES
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

fn go_scratch_out(runner: &ScriptRunner) -> PathBuf {
    let launches = runner.launches.borrow();
    let argv = &launches[0].argv;
    let at = argv.iter().position(|arg| arg == "-C").expect("-C");
    PathBuf::from(&argv[at + 1])
}

#[test]
fn consumer_go_check_runs_go_in_scratch_with_forced_env_and_cleans_up() {
    let harness = go_harness("go-current");
    let before = go_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("go.sum", "old\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "go"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(out.contains("go lockfile current"), "{out}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1);
    let argv = &launches[0].argv;
    #[expect(
        clippy::disallowed_methods,
        reason = "the test compares against the backend argv"
    )]
    let mut head = dx_process::startup_argv(&[]);
    head.extend(strings_of(&[
        "run",
        "--config=dx_build_dev",
        "@rules_dx//go/private/tools:go",
        "--",
        "-C",
    ]));
    assert_eq!(argv[..head.len()], head[..], "{argv:?}");
    assert_eq!(
        argv[head.len() + 1..],
        strings_of(&["mod", "download", "all"])[..],
        "{argv:?}"
    );
    let out_dir = PathBuf::from(&argv[head.len()]);
    let scratch = out_dir.parent().expect("scratch").to_path_buf();
    assert!(out_dir.ends_with("out"));
    assert!(!scratch.starts_with(&harness.workspace));
    assert_eq!(launches[0].cwd, harness.workspace);
    assert!(!launches[0].hermetic);
    let env: BTreeMap<&str, &str> = launches[0]
        .env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_eq!(env["GOENV"], "off");
    assert_eq!(env["GOWORK"], "off");
    assert_eq!(env["GOTOOLCHAIN"], "local");
    assert_eq!(env["GOFLAGS"], "-modcacherw");
    for key in ["GOMODCACHE", "GOPATH", "GOCACHE"] {
        let path = Path::new(env[key]);
        assert!(
            path.starts_with(&scratch) && !path.starts_with(&out_dir),
            "{key}"
        );
    }
    assert!(!scratch.exists(), "scratch must be removed: {scratch:?}");
    assert_eq!(go_bytes(&harness), before);
}

#[test]
fn consumer_go_check_with_drift_fails_and_writes_nothing() {
    let harness = go_harness("go-drift");
    let before = go_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("go.sum", "new\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "go"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        err.contains("stale generated locks: third_party/go/go.sum;"),
        "{err}"
    );
    assert!(!out.contains("lockfile current"), "{out}");
    assert_eq!(go_bytes(&harness), before);
}

#[test]
fn consumer_go_apply_writes_only_go_sum() {
    let harness = go_harness("go-apply");
    let before = go_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("go.sum", "new\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "--apply", "go"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert!(out.contains("updated go"), "{out}");
    let after = go_bytes(&harness);
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(after[2], b"new\n");
    assert!(!go_scratch_out(&runner).exists());
}

#[test]
fn consumer_go_changed_go_mod_fails_and_writes_nothing() {
    {
        let (name, files, want) = (
            "mod",
            vec![("go.sum", "new\n"), ("go.mod", "module changed\n")],
            "go changed go.mod",
        );
        let harness = go_harness(&format!("go-{name}"));
        let before = go_bytes(&harness);
        let runner = ScriptRunner::new(&[]);
        stage(&runner, &files);
        let (code, out, err) = run_with(&["update", "--apply", "go"], &runner, &harness);
        assert_eq!(code, 1_i32, "{name}: {out}{err}");
        assert!(err.contains(want), "{name}: {err}");
        assert_eq!(go_bytes(&harness), before, "{name}");
    }
}

#[test]
fn consumer_go_failing_run_fails_only_its_set() {
    let harness = go_harness("go-fail");
    let before = go_bytes(&harness);
    let key = ScriptRunner::key_for(&strings_of(&["@rules_dx//go/private/tools:go"]));
    let runner = ScriptRunner::new(&[(key.as_str(), Some(1_i32))]);
    stage(&runner, &[("go.sum", "new\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "--apply", "go"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        format!("{out}{err}").contains("failed to update go"),
        "{out}{err}"
    );
    assert_eq!(go_bytes(&harness), before);
}

#[test]
fn consumer_go_offline_and_frozen_apply_never_launch() {
    let harness = go_harness("go-offline");
    for (argv, want) in [
        (vec!["update", "--offline", "go"], "offline_required"),
        (
            vec!["update", "--apply", "--offline", "go"],
            "offline_required",
        ),
        (vec!["update", "--apply", "--frozen", "go"], "frozen_locked"),
        (
            vec!["update", "--apply", "go:github.com/google/go-cmp"],
            "whole module graph",
        ),
    ] {
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_ne!(code, 0_i32, "{argv:?}: {out}{err}");
        assert!(runner.launches.borrow().is_empty(), "{argv:?}");
        let text = format!("{out}{err}");
        assert!(text.contains(want), "{argv:?}: {text}");
        assert!(!text.contains("lockfile current"), "{argv:?}");
    }
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("go.sum", "old\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "--frozen", "go"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    assert_eq!(runner.launches.borrow().len(), 1);
}

#[test]
fn consumer_go_layout_refusal_never_launches() {
    let harness = go_harness("go-layout");
    harness.write_source(
        "third_party/go/go.mod",
        &format!("{GO_MOD}\nreplace example.com/x => ../x\n"),
    );
    for mode in ["--output=text", "--apply"] {
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&["update", mode, "go"], &runner, &harness);
        assert_ne!(code, 0_i32, "{out}{err}");
        assert!(runner.launches.borrow().is_empty());
        assert!(format!("{out}{err}").contains("local path"), "{out}{err}");
    }
}

#[cfg(unix)]
#[test]
fn consumer_check_with_a_lock_linking_outside_fails_before_launch() {
    for (argv, lock) in [
        (["update", "crates"], "consumer-rs/crates/Cargo.lock"),
        (["update", "web"], "consumer-npm/web/pnpm-lock.yaml"),
    ] {
        let harness = cargo_harness("link-out");
        let outside = harness
            .workspace
            .parent()
            .expect("parent")
            .join("outside-lock.txt");
        fs::write(&outside, b"outside\n").expect("outside");
        let at = harness.workspace.join(lock);
        fs::remove_file(&at).expect("remove lock");
        std::os::unix::fs::symlink(&outside, &at).expect("link");
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_eq!(code, 1_i32, "{out}{err}");
        assert!(err.contains("leaves the workspace"), "{err}");
        assert!(runner.launches.borrow().is_empty());
        assert_eq!(fs::read(&outside).expect("outside"), b"outside\n");
    }
}

#[cfg(unix)]
#[test]
fn consumer_check_that_writes_through_an_inside_link_is_restored() {
    let harness = cargo_harness("link-in");
    let at = harness.workspace.join("consumer-rs/crates/Cargo.lock");
    let real = harness.workspace.join("consumer-rs/crates/real.lock");
    fs::rename(&at, &real).expect("rename");
    std::os::unix::fs::symlink(&real, &at).expect("link");
    let before = fs::read(&real).expect("real");
    let runner = ScriptRunner::new(&[]);
    runner
        .writes
        .borrow_mut()
        .push((at.clone(), b"rewritten\n".to_vec()));
    let (code, out, err) = run_with(&["update", "crates"], &runner, &harness);
    assert_eq!(code, 1_i32, "{out}{err}");
    assert!(
        err.contains("check_wrote: consumer-rs/crates/Cargo.lock (restored)"),
        "{err}"
    );
    assert!(
        fs::symlink_metadata(&at)
            .expect("meta")
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&real).expect("real"), before);
}

#[test]
fn consumer_cargo_wrong_manifest_name_exits_two() {
    let harness = consumer_harness(
        "cargo-manifest",
        "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lockfile = \"//rs:Cargo.lock\", manifests = [\"//rs:cargo.toml\"])\n",
        true,
    );
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 2_i32, "{err}");
    assert!(err.contains("must be named Cargo.toml"), "{err}");
    assert!(runner.calls.borrow().is_empty());
}

const SWIFT_MODULE: &str = "swiftpm = use_extension(\"@rules_dx//swift:extensions.bzl\", \"swiftpm\")\nswiftpm.lock(name = \"swiftpm\", lock = \"//apps/swift:swiftpm.lock.json\")\n";
const SWIFT_MANIFEST: &str = "apps/swift/Package.swift";

fn swift_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, SWIFT_MODULE, true);
    harness.write_source(
        SWIFT_MANIFEST,
        "import PackageDescription\nlet package = Package(name: \"app\", dependencies: [\n    .package(url: \"https://github.com/apple/swift-argument-parser\", exact: \"1.8.2\"),\n    .package(url: \"https://github.com/apple/swift-log.git\", branch: \"main\"),\n], targets: [])\n",
    );
    harness.write_source("apps/swift/swiftpm.lock.json", "{}");
    harness.write_source(
        "apps/swift/Package.resolved",
        "{\"pins\":[],\"version\":3}\n",
    );
    harness
}

#[test]
fn consumer_swiftpm_apply_edits_the_manifest_then_updates_the_pin() {
    let harness = swift_harness("swift-apply");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &[
            "update",
            "--apply",
            "swiftpm:swift-argument-parser",
            "1.9.0",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 0_i32, "{out}{err}");
    let manifest = String::from_utf8(read_bytes(&harness, SWIFT_MANIFEST)).expect("utf8");
    assert!(manifest.contains("exact: \"1.9.0\""), "{manifest}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 2, "{launches:?}");
    let argv = &launches[0].argv;
    assert_eq!(
        argv[argv.len() - 4..],
        strings_of(&["--", "package", "update", "swift-argument-parser"])[..],
        "{argv:?}"
    );
    let lock = &launches[1].argv;
    assert_eq!(
        lock[lock.len() - 4..lock.len() - 1],
        strings_of(&["@rules_dx//swift/private/tools/lock", "--", "--dir"])[..],
        "{lock:?}"
    );
}

#[test]
fn consumer_swiftpm_refusals_launch_nothing_and_keep_the_manifest() {
    let harness = swift_harness("swift-refuse");
    let before = read_bytes(&harness, SWIFT_MANIFEST);
    let runner = ScriptRunner::new(&[]);
    for package in ["swift-log", "missing"] {
        let (code, _, err) = run_with(
            &["update", "--apply", &format!("swiftpm:{package}"), "1.0.0"],
            &runner,
            &harness,
        );
        assert_ne!(code, 0_i32, "{package}: {err}");
    }
    let (code, _, err) = run_with(
        &[
            "update",
            "--apply",
            "--frozen",
            "swiftpm:swift-argument-parser",
            "1.9.0",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    assert_eq!(read_bytes(&harness, SWIFT_MANIFEST), before);
    assert!(runner.launches.borrow().is_empty());
}

const CPAN_DIR: &str = "perl/third_party";

fn cpan_registry() -> &'static dx_families::Hub {
    dx_families::hub("cpan").expect("setup.hubs entry cpan")
}

fn cpan_files() -> [String; 3] {
    let hub = cpan_registry();
    [
        &hub.manifest,
        hub.state.as_ref().expect("cpan state"),
        hub.lock.as_ref().expect("cpan lock"),
    ]
    .map(|name| format!("{CPAN_DIR}/{name}"))
}

fn cpan_module() -> String {
    let hub = cpan_registry();
    let tag = hub.tag.as_ref().expect("cpan tag");
    let lock = hub.lock.as_ref().expect("cpan lock");
    format!(
        "cpan = use_extension(\"{}\", \"{}\")\ncpan.{tag}(name = \"cpan_deps\", lock = \"//{CPAN_DIR}:{lock}\")\n",
        hub.extension, hub.ecosystem
    )
}

fn cpan_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &cpan_module(), true);
    let [manifest, state, lock] = cpan_files();
    harness.write_source(&manifest, "requires 'Text::CSV', '== 2.06';\n");
    harness.write_source(
        &state,
        "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Text-CSV-2.06\n    pathname: I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\n",
    );
    harness.write_source(
        &lock,
        "{\"schema\":1,\"ecosystem\":\"cpan\",\"inputs\":{},\"packages\":[{\"name\":\"Text-CSV\",\"version\":\"2.06\",\"archives\":[{\"urls\":[\"https://cpan.metacpan.org/authors/id/I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\"],\"sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"strip_prefix\":\"Text-CSV-2.06\"}],\"deps\":[],\"provides\":[\"Text::CSV\"]}]}\n",
    );
    harness
}

fn cpan_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    cpan_files()
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

fn carton_tail(argv: &[String]) -> &[String] {
    let at = argv
        .iter()
        .position(|arg| arg == "@rules_dx//perl/private/tools:carton")
        .expect("carton target");
    &argv[at..]
}

#[test]
fn consumer_cpan_check_installs_the_snapshot_in_deployment_mode() {
    let harness = cpan_harness("cpan-check");
    let before = cpan_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "cpan_deps"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    let argv = &launches[0].argv;
    assert!(
        argv.iter()
            .any(|arg| arg.starts_with("--run_under=cd '") && arg.contains(CPAN_DIR)),
        "{argv:?}"
    );
    assert_eq!(
        carton_tail(argv),
        &strings_of(&[
            "@rules_dx//perl/private/tools:carton",
            "--",
            "install",
            "--deployment"
        ])[..],
        "{argv:?}"
    );
    assert_eq!(launches[0].env[0].0, "PERL_CARTON_PATH");
    assert_eq!(cpan_bytes(&harness), before);
}

#[test]
fn consumer_cpan_apply_module_runs_carton_then_the_lock_step() {
    let harness = cpan_harness("cpan-apply");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "cpan_deps:Text::CSV"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0_i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 2, "{launches:?}");
    assert_eq!(
        carton_tail(&launches[0].argv),
        &strings_of(&[
            "@rules_dx//perl/private/tools:carton",
            "--",
            "update",
            "Text::CSV"
        ])[..]
    );
    assert_eq!(
        launches[1].argv[launches[1].argv.len() - 4..launches[1].argv.len() - 1],
        strings_of(&["@rules_dx//perl/private/tools/lock", "--", "--dir"])[..]
    );
}

#[test]
fn consumer_cpan_refusals_launch_nothing() {
    let harness = cpan_harness("cpan-refuse");
    let before = cpan_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--offline", "cpan_deps"], &runner, &harness);
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_6, _, err_6) = run_with(
        &["update", "--apply", "--frozen", "cpan_deps:Text::CSV"],
        &runner,
        &harness,
    );
    assert_eq!(code_6, 1_i32, "{err_6}");
    assert!(err_6.contains("frozen_locked"), "{err_6}");
    let (code_5, _, err_5) = run_with(
        &["update", "--apply", "--offline", "cpan_deps:Text::CSV"],
        &runner,
        &harness,
    );
    assert_eq!(code_5, 1_i32, "{err_5}");
    assert!(err_5.contains("offline_required"), "{err_5}");
    let (code_4, _, err_4) = run_with(&["update", "cpan_deps:Text::CSV"], &runner, &harness);
    assert_eq!(code_4, 1_i32, "{err_4}");
    assert!(err_4.contains("update_set_unsupported"), "{err_4}");
    assert!(runner.launches.borrow().is_empty());
    assert_eq!(cpan_bytes(&harness), before);
}

const CABAL_MODULE: &str = "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//hs:cabal.lock.json\")\n";
const CABAL_FILES: [&str; 4] = [
    "hs/cabal.project",
    "hs/cabal.project.freeze",
    "hs/cabal.lock.json",
    "hs/app.cabal",
];

fn cabal_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, CABAL_MODULE, true);
    harness.write_source("hs/cabal.project", "packages: .\n");
    harness.write_source(
        "hs/cabal.project.freeze",
        "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n",
    );
    harness.write_source(
        "hs/cabal.lock.json",
        "{\"packages\":[{\"name\":\"base\",\"version\":\"4.20.2.0\"},{\"name\":\"safe\",\"version\":\"0.3.21\"}]}\n",
    );
    harness.write_source(
        "hs/app.cabal",
        "cabal-version: 3.0\nname: app\nversion: 0.1.0.0\nbuild-type: Simple\n\nlibrary\n  build-depends: base, safe ==0.3.21\n",
    );
    harness
}

fn cabal_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    CABAL_FILES
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

#[test]
fn consumer_cabal_check_runs_the_lock_step_in_check_mode() {
    let harness = cabal_harness("cabal-check");
    let before = cabal_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "hackage"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(launches[0].argv.last().map(String::as_str), Some("--check"));
    assert_eq!(cabal_bytes(&harness), before);
}

#[test]
fn consumer_cabal_apply_runs_the_lock_step() {
    let harness = cabal_harness("cabal-apply");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "hackage"], &runner, &harness);
    assert_eq!(code, 0_i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(
        launches[0].argv.iter().nth_back(3).map(String::as_str),
        Some("@rules_dx//haskell/private/tools/lock")
    );
}

#[test]
fn consumer_cabal_apply_package_rewrites_the_bound_then_resolves() {
    let harness = cabal_harness("cabal-bound");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "hackage:safe", "0.3.22"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0_i32, "{out}{err}");
    let cabal = String::from_utf8(read_bytes(&harness, "hs/app.cabal")).expect("utf8");
    assert!(cabal.contains("safe ==0.3.22"), "{cabal}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(
        launches[0].argv.iter().nth_back(3).map(String::as_str),
        Some("@rules_dx//haskell/private/tools/lock")
    );
}

#[test]
fn consumer_cabal_refusals_launch_nothing() {
    let harness = cabal_harness("cabal-refuse");
    let before = cabal_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--offline", "hackage"], &runner, &harness);
    assert_eq!(code, 1_i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_3, _, err_3) = run_with(
        &["update", "--apply", "--frozen", "hackage"],
        &runner,
        &harness,
    );
    assert_eq!(code_3, 1_i32, "{err_3}");
    assert!(err_3.contains("frozen_locked"), "{err_3}");
    let (code_2, _, err_2) = run_with(
        &["update", "--apply", "hackage:missing", "1.0"],
        &runner,
        &harness,
    );
    assert_ne!(code_2, 0_i32, "{err_2}");
    assert!(runner.launches.borrow().is_empty());
    assert_eq!(cabal_bytes(&harness), before);
}
