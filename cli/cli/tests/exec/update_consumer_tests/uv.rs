use super::harness::Outcomes;
use super::harness::UV_MODULE;
use super::harness::consumer_harness;
use super::harness::outcomes;
use super::harness::read_bytes;
use super::harness::rewrite_lock;
use super::harness::run_consumer;
use super::harness::run_reporting_lock;
use super::harness::run_with;
use super::harness::set_outcomes;
use super::harness::uv_call;
use crate::test_support::Harness;
use crate::test_support::PYPROJECT;
use crate::test_support::UV_LOCK;
use crate::test_support::event_kinds;
use crate::test_support::graph_rule;
use crate::test_support::json_events;
use crate::update_live::ScriptRunner;
use dx_process::root_lock;
use std::fs;
use std::path::Path;

#[test]
fn consumer_bare_check_runs_configured_sets_and_no_phantoms() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) = run_consumer(&["update", "--output=json"], &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_current", "deps-frontend"),
            ("update_set_current", "deps-worker"),
        ])
    );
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
    let cases: [(&[&str], Outcomes); 2] = [
        (
            &["update", "--output=json"],
            outcomes(&[
                ("backend_unavailable", "deps-frontend"),
                ("backend_unavailable", "deps-worker"),
                ("update_recovery", "deps-frontend,deps-worker"),
            ]),
        ),
        (
            &["update", "--apply", "deps-worker", "--output=json"],
            outcomes(&[
                ("backend_unavailable", "deps-worker"),
                ("update_recovery", "deps-worker"),
            ]),
        ),
    ];
    for (argv, want) in cases {
        let mut runner = ScriptRunner::new(&[]);
        runner.pinned = false;
        let (code, out, err, _) = run_consumer(argv, &runner);
        assert_eq!(code, 1i32, "{argv:?}: {out}{err}");
        assert_eq!(set_outcomes(&out), want, "{argv:?}");
        assert!(runner.calls.borrow().is_empty(), "{argv:?}");
    }
}

fn script_resolution(harness: &Harness, base: &Path, rel: &str) {
    let file = base.join(rel);
    dx_testing::write(&file, b"");
    harness.query.script_stdout(&format!("{rel}\n"));
    harness.query.script_stdout("");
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
    let verbs: Vec<bool> = calls
        .iter()
        .map(|argv| argv.contains(&"build".to_owned()))
        .collect();
    assert_eq!(
        verbs,
        [false, true, false, true],
        "one cquery and one build per tool: {calls:?}"
    );
    for call in &calls[..2] {
        assert!(
            call.contains(&"@rules_dx//core/quality/artifacts:uv".to_owned()),
            "{call:?}"
        );
        assert!(
            !call.iter().any(|arg| arg.contains("repository_disable")),
            "{call:?}"
        );
    }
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
    let (code, out, err) = run_with(&["update", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let unavailable: Vec<(&str, &str)> = events
        .iter()
        .filter(|event| event["code"] == "backend_unavailable")
        .map(|event| {
            (
                event["correlation"].as_str().unwrap_or_default(),
                event["message"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        unavailable.iter().map(|found| found.0).collect::<Vec<_>>(),
        ["update:deps-frontend", "update:deps-worker"],
        "{out}"
    );
    for (_, message) in unavailable {
        assert!(
            message.contains("no such repository '@dx_tools'"),
            "{message}"
        );
    }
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
    let (code, out, err) = run_with(&["update", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("backend_unavailable", "deps-frontend"),
            ("backend_unavailable", "deps-worker"),
            ("update_recovery", "deps-frontend,deps-worker"),
        ])
    );
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn consumer_offline_applies_never_query_bazel() {
    let mut runner = ScriptRunner::new(&[]);
    runner.pinned = false;
    let harness = consumer_harness("rejected", UV_MODULE, true);
    let (_, out, err) = run_with(
        &["update", "--apply", "--offline", "deps-worker"],
        &runner,
        &harness,
    );
    assert!(harness.query.calls.borrow().is_empty(), "{out}{err}");
    assert!(harness.query.info_calls.borrow().is_empty());
}

#[test]
fn consumer_uv_of_another_version_is_unavailable_and_never_clean() {
    for version in [None, Some("uv 0.11.0".to_owned())] {
        let mut runner = ScriptRunner::new(&[]);
        runner.version = version;
        let (code, out, err, _) = run_consumer(&["update", "--output=json"], &runner);
        assert_eq!(code, 1i32, "{out}{err}");
        assert_eq!(
            set_outcomes(&out),
            outcomes(&[
                ("backend_unavailable", "deps-frontend"),
                ("backend_unavailable", "deps-worker"),
                ("update_recovery", "deps-frontend,deps-worker"),
            ])
        );
        assert!(runner.calls.borrow().is_empty());
    }
}

#[test]
fn consumer_failed_uv_fails_its_set_and_keeps_the_others() {
    let runner = ScriptRunner::new(&[("consumer-uv:apps/frontend", Some(1i32))]);
    let (code, out, err, _) = run_consumer(&["update", "--output=json"], &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_failed", "deps-frontend"),
            ("update_set_current", "deps-worker"),
            ("update_recovery", "deps-frontend"),
        ])
    );
    assert_eq!(
        *runner.calls.borrow(),
        vec![
            uv_call(true, "apps/frontend"),
            uv_call(true, "services/worker")
        ]
    );
    let signalled = ScriptRunner::new(&[("consumer-uv:services/worker", None)]);
    let mut unlaunchable = ScriptRunner::new(&[]);
    unlaunchable.io_error = true;
    for (name, runner_each, argv, expected) in [
        (
            "signalled",
            signalled,
            &["update", "--apply", "deps-worker", "--output=json"][..],
            dx_error::EXIT_FAILURE,
        ),
        (
            "unlaunchable",
            unlaunchable,
            &["update", "deps-worker", "--output=json"][..],
            dx_error::EXIT_INFRA,
        ),
    ] {
        let (code_each, out_each, err_each, _) = run_consumer(argv, &runner_each);
        assert_eq!(code_each, expected, "{name}: {out_each}{err_each}");
        assert_eq!(
            set_outcomes(&out_each),
            outcomes(&[
                ("update_failed", "deps-worker"),
                ("update_recovery", "deps-worker"),
            ]),
            "{name}"
        );
    }
}

#[test]
fn consumer_uv_settings_outside_the_closure_are_unsupported() {
    let harness = consumer_harness("settings", UV_MODULE, true);
    harness.write_source(
        "apps/frontend/uv.toml",
        "exclude-newer = \"2020-01-01T00:00:00Z\"\n",
    );
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_unsupported", "deps-frontend"),
            ("update_set_current", "deps-worker"),
            ("update_recovery", "deps-frontend"),
        ])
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
    let (code_25, out_7, err_25) = run_with(
        &["update", "--apply", "deps-worker", "--output=json"],
        &runner_9,
        &harness_2,
    );
    assert_eq!(code_25, 1i32, "{out_7}{err_25}");
    assert_eq!(
        set_outcomes(&out_7),
        outcomes(&[
            ("update_set_unsupported", "deps-worker"),
            ("update_recovery", "deps-worker"),
        ])
    );
    assert!(runner_9.calls.borrow().is_empty());
}

#[test]
fn consumer_partial_update_names_the_kept_locks_for_discard() {
    let harness = consumer_harness("partial", UV_MODULE, true);
    let runner = ScriptRunner::new(&[("consumer-uv:services/worker", Some(1i32))]);
    runner.writes.borrow_mut().push((
        harness.workspace.join("apps/frontend/uv.lock"),
        b"refreshed\n".to_vec(),
    ));
    let (code, out, err) = run_with(&["update", "--apply", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_success", "deps-frontend"),
            ("update_failed", "deps-worker"),
            ("update_recovery", "deps-worker"),
        ])
    );
    let events = json_events(&out);
    let recovery = events
        .iter()
        .find(|event| event["code"] == "update_recovery")
        .and_then(|event| event["message"].as_str())
        .unwrap_or_default();
    assert!(
        recovery.contains("apps/frontend/uv.lock"),
        "the kept success is named for discard: {recovery}"
    );
}

#[test]
fn consumer_selective_update_runs_one_directory() {
    let harness = consumer_harness("sets", UV_MODULE, true);
    let runner = ScriptRunner::new(&[]);
    rewrite_lock(&runner, &harness, "services/worker/uv.lock");
    let (code, out, err) = run_with(
        &["update", "--apply", "deps-worker", "--output=json"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[("update_set_success", "deps-worker")])
    );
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
fn consumer_update_refreshes_the_root_lock_after_an_applied_set_or_a_whole_update() {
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
    let failing = [
        ("consumer-uv:apps/frontend", Some(1i32)),
        ("consumer-uv:services/worker", Some(1i32)),
    ];
    for (argv, refreshed) in [
        (&["update", "--apply"][..], true),
        (
            &["update", "--apply", "deps-frontend", "deps-worker"][..],
            false,
        ),
    ] {
        let runner = ScriptRunner::new(&failing);
        let (code, out, err) = run_with(argv, &runner, &locked_harness());
        assert_eq!(code, 1i32, "{out}{err}");
        assert_eq!(
            runner.calls.borrow().contains(&refresh),
            refreshed,
            "{argv:?} {out}{err}"
        );
    }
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

const SCOPED_MODULE: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"web\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\nuv.project(hub_name = \"worker\", pyproject = \"//services/worker:pyproject.toml\", lock = \"//services/worker:uv.lock\")\nuse_repo(uv, \"web\", \"worker\")\n";

fn scoped_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, SCOPED_MODULE, true);
    harness.write_source("apps/frontend/BUILD.bazel", "");
    harness.write_source("apps/frontend/main.py", "");
    harness.write_source("services/worker/BUILD.bazel", "");
    harness
}

fn script_mapping(harness: &Harness) {
    harness
        .query
        .script_stdout(r#"{"web": "rules_py++uv+web", "worker": "rules_py++uv+worker"}"#);
}

#[test]
fn consumer_scopes_select_the_sets_their_targets_use() {
    let frontend = graph_rule(
        "//apps/frontend:app",
        &["//apps/frontend:main.py", "@web//anyio"],
        &[],
    );
    let borrowing = graph_rule("//services/worker:job", &["@web//anyio"], &[]);
    let plain = graph_rule("//services/worker:docs", &[], &[]);
    let not_used = "services/worker/uv.lock (set worker-worker)";
    let cases = [
        (
            "apps/frontend/main.py",
            Some(frontend),
            &["apps/frontend"][..],
            None,
        ),
        (
            "//services/worker/...",
            Some(borrowing),
            &["apps/frontend"],
            Some(not_used),
        ),
        (
            "//services/worker:docs",
            Some(plain),
            &[],
            Some("//services/worker:docs"),
        ),
        ("worker-worker", None, &["services/worker"], None),
        ("//...", None, &["apps/frontend", "services/worker"], None),
    ];
    for (scope, rule, dirs, note) in cases {
        for options in [&[][..], &["--quiet"], &["--output=json"]] {
            let harness = scoped_harness("scoped");
            let is_file = harness.workspace.join(scope).is_file();
            if let Some(ref known) = rule {
                if is_file {
                    harness.query.script_graph(std::slice::from_ref(known));
                }
                script_mapping(&harness);
                harness.query.script_graph(std::slice::from_ref(known));
            }
            let runner = ScriptRunner::new(&[]);
            let argv = [&["update", scope], options].concat();
            let (code, out, err) = run_with(&argv, &runner, &harness);
            let context = format!("{scope} {options:?}: {out}{err}");
            assert_eq!(code, 0i32, "{context}");
            let want: Vec<_> = dirs.iter().map(|dir| uv_call(true, dir)).collect();
            assert_eq!(*runner.calls.borrow(), want, "{context}");
            assert!(harness.query.outputs.borrow().is_empty(), "{context}");
            let noted = if options.contains(&"--output=json") {
                json_events(&out)
                    .iter()
                    .find(|event| event["code"] == "update_unchecked")
                    .map(|event| event["message"].to_string())
            } else {
                out.lines()
                    .find(|line| line.starts_with("not checked: "))
                    .map(str::to_owned)
            };
            assert_eq!(noted.is_some(), note.is_some(), "{context}");
            assert!(
                noted.unwrap_or_default().contains(note.unwrap_or_default()),
                "{context}"
            );
        }
    }
}

#[test]
fn consumer_apply_with_an_unreadable_graph_writes_nothing() {
    for flags in [&["--apply"][..], &["--apply", "--prune"]] {
        let harness = scoped_harness("scoped-unreadable");
        script_mapping(&harness);
        harness.query.script_failure(
            7i32,
            "ERROR: package contains errors: apps/frontend: syntax error at 'x'\n",
        );
        let files = [
            "MODULE.bazel",
            "apps/frontend/pyproject.toml",
            "apps/frontend/uv.lock",
        ];
        let before = files.map(|file| read_bytes(&harness, file));
        let runner = ScriptRunner::new(&[]);
        let argv = [&["update", "//apps/frontend/...", "--output=json"], flags].concat();
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_ne!(code, 0i32, "{out}{err}");
        assert_eq!(
            set_outcomes(&out),
            outcomes(&[("query_failed", "")]),
            "{out}{err}"
        );
        assert!(runner.calls.borrow().is_empty(), "{out}{err}");
        assert_eq!(files.map(|file| read_bytes(&harness, file)), before);
    }
}

#[test]
fn consumer_unknown_and_unowned_selectors_fail_closed() {
    for selector in ["cargo", "docs/cli/README.md"] {
        let runner = ScriptRunner::new(&[]);
        let (code, out, err, _) =
            run_consumer(&["update", "--apply", selector, "--output=json"], &runner);
        assert_eq!(code, 2i32, "{selector}: {out}{err}");
        assert_eq!(
            set_outcomes(&out),
            outcomes(&[("invalid_scope", "")]),
            "{selector}"
        );
        assert!(out.contains("deps-frontend, deps-worker"), "{out}");
        assert!(runner.calls.borrow().is_empty(), "{selector}");
    }
}

#[test]
fn consumer_selective_check_is_unsupported_without_launch() {
    let runner = ScriptRunner::new(&[]);
    let (code, out, err, _) =
        run_consumer(&["update", "deps-frontend:anyio", "--output=json"], &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_unsupported", "deps-frontend"),
            ("update_recovery", "deps-frontend"),
        ])
    );
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn consumer_missing_lock_fails_check_without_launch() {
    let harness = consumer_harness("missing-lock", UV_MODULE, false);
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "deps-worker", "--output=json"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_failed", "deps-worker"),
            ("update_recovery", "deps-worker"),
        ])
    );
    assert!(runner.calls.borrow().is_empty());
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
    let (code, out, err, _) = run_consumer(
        &[
            "update",
            "--apply",
            "--offline",
            "deps-worker",
            "--output=json",
        ],
        &runner,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("offline_required", "deps-worker"),
            ("update_recovery", "deps-worker"),
        ])
    );
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn consumer_invalid_config_fails_before_any_backend() {
    let harness = consumer_harness(
        "invalid",
        "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"deps\")\n",
        true,
    );
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--output=json"], &runner, &harness);
    assert_eq!(code, 2i32, "{out}{err}");
    assert_eq!(set_outcomes(&out), outcomes(&[("invalid_config", "")]));
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn update_names_the_missing_root_lock_and_what_creates_it() {
    for (words, verb) in [
        (&["update"][..], "checked"),
        (&["update", "--apply"][..], "updated"),
    ] {
        let runner = ScriptRunner::new(&[]);
        let harness = consumer_harness("lockless", UV_MODULE, true);
        let (_, out, err) = run_reporting_lock(words, &runner, &harness);
        let expected = format!("not {verb}: {} does not exist", root_lock::ROOT_LOCK);
        assert!(out.contains(&expected), "{words:?}: {out}{err}");
        assert!(out.contains("--lockfile_mode=update"), "{words:?}: {out}");
    }
}
