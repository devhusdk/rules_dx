use super::test_support::{Harness, Launch, invocation};
use dx_error::code::ErrorCode;
use dx_plan::args::parse;
use dx_plan::plan::BAZEL_SETTINGS;
use dx_plan::resolve::QueryResult;
use dx_testing::cli::{
    event, event_kinds, events_of_kind, json_events, next_steps, stderr_diagnostics,
};
use serde_json::{Value, json};

fn deploy_query_output(output: &str) -> QueryResult {
    QueryResult {
        code: Some(0),
        stderr: Vec::new(),
        stdout: output.as_bytes().to_vec(),
    }
}

fn launch(verb: &str, target: &str, app_args: &[&str]) -> Launch {
    Launch::new(verb, &[target], app_args)
}

fn harness_with_deploy(name: &str, cquery_stdout: &str) -> Harness {
    let harness = Harness::new(name);
    harness
        .query
        .outputs
        .borrow_mut()
        .push(deploy_query_output(cquery_stdout));
    harness
}

#[test]
fn deploy_empty_and_multiple_are_pre_exec() {
    let harness = Harness::new("deploy-count-empty");
    let (code, _, err) = harness.run(&["deploy"]);
    assert_eq!(code, 2i32, "{err}");
    assert_eq!(
        err,
        invalid_scope(
            "dx deploy needs exactly one label, got 0: pass a deploy label such as //deploy:production"
        )
    );
    let harness_11 = Harness::new("deploy-count-multi");
    let (code_4, _, err_12) = harness_11.run(&["deploy", "//a:one", "//b:two"]);
    assert_eq!(code_4, 2i32, "{err_12}");
    assert_eq!(
        err_12,
        invalid_scope(
            "dx deploy needs exactly one label, got 2: pass a deploy label such as //deploy:production"
        )
    );
}

#[test]
fn deploy_without_one_label_lists_the_labels_of_the_repo() {
    for (words, problem) in [
        (
            &["deploy"][..],
            "dx deploy needs exactly one label, got 0: pass a deploy label such as //deploy:production",
        ),
        (
            &["deploy", "--apply", "//..."][..],
            "unsupported deploy scope \"//...\": pass exactly one deploy label such as //deploy:production (a pattern like //... only dry runs, and files and directories are not deployable)",
        ),
    ] {
        let harness = harness_with_queries(
            "deploy-hint",
            vec![
                deploy_query_output("//deploy:production\n//deploy:staging\n"),
                deploy_query_output("//deploy:production\n"),
            ],
        );
        let (code, _, err) = harness.run(words);
        assert_eq!(code, 2i32, "{err}");
        assert_eq!(
            err,
            invalid_scope(&format!(
                "{problem}\ndeploy labels in this repo:\n  //deploy:production (release)\n  //deploy:staging"
            ))
        );
    }
}

fn invalid_scope(message: &str) -> String {
    format!(
        "dx: invalid_scope: {message}\n{}\nnext: check the target or path scope and run the command again.\n",
        ErrorCode::InvalidScope.explanation()
    )
}

fn dry_run(label: &str, app_args: &str) -> String {
    format!(
        "Dry run of {label} (nothing published; publish with: dx deploy --apply {label}{app_args})\n"
    )
}

fn harness_with_queries(name: &str, outputs: Vec<QueryResult>) -> Harness {
    let harness = Harness::new(name);
    harness.query.outputs.borrow_mut().extend(outputs);
    harness
}

#[test]
fn deploy_pattern_dry_runs_each_release_deployment_and_names_the_failed_one_even_when_quiet() {
    let cases = [
        (
            &["deploy", "//..."][..],
            format!(
                "Running deploy build for //deploy:a\ndx: //deploy:a exited 4\nRunning deploy build for //deploy:b\n{}",
                dry_run("//deploy:b", "")
            ),
        ),
        (
            &["deploy", "--quiet", "//..."][..],
            "dx: //deploy:a exited 4\n".to_owned(),
        ),
    ];
    for (words, stderr) in cases {
        let harness = harness_with_queries(
            "deploy-pattern-release",
            vec![
                deploy_query_output("//deploy:a\n//deploy:b\n"),
                deploy_query_output("True|release|None|True"),
                deploy_query_output("True|release|None|True"),
            ],
        );
        harness.write_source("vendor/BUILD.bazel", "# dx:exclude\n");
        let inv = invocation(words);
        let mut err = Vec::new();
        let run = harness.probe_streams(
            &inv,
            &[Some(0i32), Some(4i32), Some(0i32), Some(0i32)],
            &mut Vec::new(),
            &mut err,
        );
        let err_text = String::from_utf8(err).expect("stderr");
        assert_eq!(
            (run.code, err_text.as_str()),
            (4i32, stderr.as_str()),
            "{words:?}"
        );
        assert_eq!(
            run.launches(),
            [
                launch("build", "//deploy:a", &[]),
                launch("run", "//deploy:a", &[]),
                launch("build", "//deploy:b", &[]),
                launch("run", "//deploy:b", &[]),
            ],
            "build and dry run of both"
        );
        let release = harness.query.expressions.borrow()[0].clone();
        assert_eq!(
            release,
            r#"attr(tags, "[\[ ]release[,\]]", kind("^deployment rule$", (set("//...") except set("//vendor/..."))))"#
        );
        let partial = harness.query.calls.borrow()[0].clone();
        assert!(partial.contains(&"--keep_going".to_owned()), "{partial:?}");
    }
}

#[test]
fn deploy_pattern_with_a_package_that_does_not_load_runs_the_rest_and_fails() {
    let harness = harness_with_queries(
        "deploy-pattern-partial",
        vec![
            QueryResult {
                code: Some(3),
                stderr: b"ERROR: /w/broken/BUILD.bazel:1:1: name 'x' is not defined\n".to_vec(),
                stdout: b"//deploy:a\n".to_vec(),
            },
            deploy_query_output("True|release|None|True"),
        ],
    );
    let inv = invocation(&["deploy", "//..."]);
    let mut err = Vec::new();
    let run = harness.probe_streams(&inv, &[Some(0i32), Some(0i32)], &mut Vec::new(), &mut err);
    let err_text = String::from_utf8(err).expect("stderr");
    assert_eq!(run.code, 1i32, "{err_text}");
    assert_eq!(
        run.launches(),
        [
            launch("build", "//deploy:a", &[]),
            launch("run", "//deploy:a", &[]),
        ]
    );
    assert_eq!(
        err_text,
        format!(
            "ERROR: /w/broken/BUILD.bazel:1:1: name 'x' is not defined\nRunning deploy build for //deploy:a\n{}dx: some packages in //... did not load, so their release deployments did not run\n",
            dry_run("//deploy:a", "")
        )
    );
}

#[test]
fn deploy_pattern_without_release_deployments_succeeds() {
    let harness = harness_with_queries("deploy-pattern-none", vec![deploy_query_output("")]);
    let (code, _, err) = harness.run(&["deploy", "//..."]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(err, "dx: no release deployments in //...\n");
}

#[test]
fn deploy_pattern_with_apply_and_path_are_pre_exec() {
    let harness = Harness::new("deploy-pattern");
    let (code, _, err) = harness.run(&["deploy", "--apply", "//..."]);
    assert_eq!(code, 2i32, "{err}");
    assert_eq!(
        err,
        invalid_scope(
            r#"unsupported deploy scope "//...": pass exactly one deploy label such as //deploy:production (a pattern like //... only dry runs, and files and directories are not deployable)"#
        )
    );
    let harness_10 = Harness::new("deploy-path");
    harness_10.write_source("pkg/a.py", "x = 1\n");
    let (code_3, _, err_11) = harness_10.run(&["deploy", "pkg/a.py"]);
    assert_eq!(code_3, 2i32, "{err_11}");
    assert_eq!(
        err_11,
        invalid_scope(
            r#"unsupported deploy scope "pkg/a.py": pass exactly one deploy label such as //deploy:production (a pattern like //... only dry runs, and files and directories are not deployable)"#
        )
    );
}

#[test]
fn deploy_not_deployable_is_pre_exec() {
    let harness = harness_with_deploy("deploy-not", "False|NONE|NONE|False");
    let (code, _, err) = harness.run(&["deploy", "//pkg:lib"]);
    assert_eq!(code, 2i32, "{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "not_deployable",
            "not deployable //pkg:lib: target provides no DeployInfo and is not executable; pass a deployment target or an executable"
        )]
    );
}

#[test]
fn deploy_incompatible_target_is_named_as_such_and_a_pattern_skips_it() {
    let harness = harness_with_deploy("deploy-incompatible", "incompatible");
    let (code, _, err) = harness.run(&["deploy", "//deploy:win"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(
        err.contains("not deployable //deploy:win: it is incompatible with this platform"),
        "{err}"
    );
    let release = harness_with_queries(
        "deploy-incompatible-release",
        vec![
            deploy_query_output("//deploy:b\n//deploy:win\n"),
            deploy_query_output("True|release|None|True"),
            deploy_query_output("incompatible"),
        ],
    );
    let (release_code, _, release_err) = release.run(&["deploy", "//..."]);
    assert_eq!(release_code, 0i32, "{release_err}");
    assert!(
        release_err.contains(&dry_run("//deploy:b", "")),
        "{release_err}"
    );
    assert!(
        release_err.contains("skipped //deploy:win: incompatible with this platform\n"),
        "{release_err}"
    );
}

#[test]
fn deploy_executable_without_provider_runs() {
    let harness = harness_with_deploy("deploy-exe", "False|NONE|NONE|True");
    let (code, _, err) = harness.run(&["deploy", "--apply", "//app:bin"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(err, "Running deploy for //app:bin (build_mode release)\n");
}

#[test]
fn deploy_signalled_app_exits_128_plus_the_signal() {
    let mut harness = harness_with_deploy("deploy-app-signal", "False|NONE|NONE|True");
    harness.app_signal = Some(11i32);
    let (code, _, err) = harness.run(&["deploy", "--apply", "//app:bin"]);
    assert_eq!(code, 139i32, "{err}");
    assert!(
        err.starts_with("Running deploy for //app:bin (build_mode release)\n"),
        "{err}"
    );
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "application_failed",
            "bazel run //app:bin terminated by signal 11"
        )]
    );
    assert_eq!(next_steps(&err).len(), 1usize, "{err}");
}

#[test]
fn deploy_without_apply_runs_the_dry_run() {
    let harness = harness_with_deploy("deploy-check", "True|release|None|True");
    let (code, _, err) = harness.run(&["deploy", "//deploy:prod", "--", "--port=8080"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        err,
        format!(
            "Running deploy build for //deploy:prod\n{}",
            dry_run("//deploy:prod", " -- --port=8080")
        )
    );
    let harness_9 = harness_with_deploy("deploy-check-probe", "True|release|None|True");
    let inv = invocation(&["deploy", "//deploy:prod", "--", "--port=8080"]);
    let run = harness_9.probe_with(&inv, &[Some(0i32), Some(0i32)]);
    assert_eq!(run.code, 0i32, "{run:?}");
    assert_eq!(
        run.launches(),
        [
            launch("build", "//deploy:prod", &[]),
            launch("run", "//deploy:prod", &["--port=8080"]),
        ],
        "build then dry run"
    );
    assert!(
        !run.argv[0].contains(&"--port=8080".to_owned()),
        "app args stay out of the validation build: {run:?}"
    );
    let seen_env = harness_9.seen_env.borrow();
    assert!(
        seen_env[1].contains(&("DX_DEPLOY_LIVE".to_owned(), "0".to_owned())),
        "{seen_env:?}"
    );
}

#[test]
fn deploy_without_apply_only_builds_a_plain_executable() {
    let harness = harness_with_deploy("deploy-check-exe", "False|NONE|NONE|True");
    let inv = invocation(&["deploy", "//app:bin"]);
    let mut err = Vec::new();
    let run = harness.probe_streams(&inv, &[Some(0i32)], &mut Vec::new(), &mut err);
    let err_10 = String::from_utf8(err).expect("stderr");
    assert_eq!(run.code, 0i32, "{err_10}");
    assert_eq!(
        run.launches(),
        [launch("build", "//app:bin", &[])],
        "a plain executable never runs without --apply"
    );
    assert_eq!(
        err_10,
        "Running deploy build for //app:bin\nValidated //app:bin (built, not published; publish with: dx deploy --apply //app:bin)\n"
    );
}

#[test]
fn deploy_dry_run_failure_keeps_the_code_and_skips_the_hint() {
    let harness = harness_with_deploy("deploy-check-runfail", "True|release|None|True");
    let inv = invocation(&["deploy", "//deploy:prod"]);
    let mut err = Vec::new();
    let run = harness.probe_streams(&inv, &[Some(0i32), Some(5i32)], &mut Vec::new(), &mut err);
    let err_9 = String::from_utf8(err).expect("stderr");
    assert_eq!(run.code, 5i32, "{err_9}");
    assert_eq!(
        err_9,
        "Running deploy build for //deploy:prod\ndx: //deploy:prod exited 5\n"
    );
}

#[test]
fn deploy_apply_in_an_agent_session_runs() {
    let harness = harness_with_deploy("deploy-agent", "True|release|None|True");
    let mut inv = invocation(&["deploy", "--apply", "//deploy:prod"]);
    inv.agent = true;
    let runner = harness.runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = dx_exec_deploy::execute_deploy(&inv, harness.env(&runner, &mut out, &mut err));
    let text = String::from_utf8(err).expect("stderr");
    assert_eq!(code, 0i32, "{text}");
    assert_eq!(
        text,
        "Running deploy for //deploy:prod (build_mode release)\n"
    );
    assert!(!harness.seen_env.borrow().is_empty(), "the deploy ran");
}

#[test]
fn deploy_check_reports_build_failures() {
    let harness = harness_with_deploy("deploy-check-fail", "True|release|None|True");
    let inv = invocation(&["deploy", "//deploy:prod"]);
    let run = harness.probe_with(&inv, &[Some(4i32)]);
    assert_eq!(run.code, 4i32, "{run:?}");
    assert_eq!(run.launches(), [launch("build", "//deploy:prod", &[])]);
}

#[test]
fn deploy_flag_over_attr_precedence() {
    let harness = harness_with_deploy("deploy-prec", "True|debug|None|True");
    let inv = invocation(&["deploy", "--apply", "--release", "//deploy:prod"]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    assert_eq!(run.code, 0i32);
    assert_eq!(
        run.launches(),
        [
            launch("build", "//deploy:prod", &[]),
            launch("run", "//deploy:prod", &[]),
        ]
    );
    let calls = harness.query.calls.borrow();
    let cquery = &calls[0];
    assert!(cquery.contains(&"cquery".to_owned()), "{cquery:?}");
    assert_eq!(
        cquery.last(),
        Some(&"//deploy:prod".to_owned()),
        "{cquery:?}"
    );
    for setting in BAZEL_SETTINGS {
        assert!(cquery.contains(&setting.to_owned()), "{cquery:?}");
    }
    for argv in &run.argv {
        for setting in BAZEL_SETTINGS {
            assert!(argv.contains(&setting.to_owned()), "{argv:?}");
        }
    }
    assert!(
        run.argv[0].contains(&"--config=dx_build_release".to_owned()),
        "{run:?}"
    );
    assert!(
        run.argv[1].contains(&"--config=dx_build_release".to_owned()),
        "{run:?}"
    );
    let seen_env = harness.seen_env.borrow();
    assert!(
        seen_env[1].contains(&("DX_BUILD_MODE".to_owned(), "release".to_owned())),
        "{seen_env:?}"
    );
    assert!(
        seen_env[1].contains(&("DX_DEPLOY_LIVE".to_owned(), "1".to_owned())),
        "{seen_env:?}"
    );
    let harness_6 = harness_with_deploy("deploy-attr", "True|debug|None|True");
    let inv_3 = invocation(&["deploy", "--apply", "//deploy:prod"]);
    let run_4 = harness_6.probe_with(&inv_3, &[Some(0i32)]);
    assert_eq!(run_4.code, 0i32);
    assert!(
        run_4.argv[0].contains(&"--config=dx_build_debug".to_owned()),
        "{run_4:?}"
    );
}

#[test]
fn deploy_preserves_exit_codes_and_forwards_args() {
    let harness = harness_with_deploy("deploy-buildfail", "True|release|None|True");
    let inv = invocation(&["deploy", "--apply", "//deploy:prod", "--", "--port=8080"]);
    let run = harness.probe_with(&inv, &[Some(3i32)]);
    assert_eq!(run.code, 3i32);
    assert_eq!(
        run.launches(),
        [launch("build", "//deploy:prod", &[])],
        "run never launches after build failure"
    );
    let harness_5 = harness_with_deploy("deploy-runfail", "True|release|None|True");
    let inv_2 = invocation(&["deploy", "--apply", "//deploy:prod", "--", "--port=8080"]);
    let run_3 = harness_5.probe_with(&inv_2, &[Some(0i32), Some(7i32)]);
    assert_eq!(run_3.code, 7i32);
    assert_eq!(
        run_3.launches(),
        [
            launch("build", "//deploy:prod", &[]),
            launch("run", "//deploy:prod", &["--port=8080"]),
        ]
    );
}

fn disk_low(harness: &Harness) -> String {
    format!(
        "1.0 MiB free at {}; free disk space with `dx clean --disk --apply`",
        harness.workspace_guard.path().display()
    )
}

#[test]
fn deploy_app_exit_36_on_a_nearly_full_disk_keeps_the_code() {
    let mut harness = harness_with_deploy("deploy-app-36", "True|release|None|True");
    harness.free_disk_bytes = Some(1 << 20i32);
    let inv = invocation(&["deploy", "--apply", "//deploy:prod"]);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let run = harness.probe_streams(&inv, &[Some(0i32), Some(36i32)], &mut out, &mut err);
    let (out_2, err_7) = (
        String::from_utf8(out).expect("stdout"),
        String::from_utf8(err).expect("stderr"),
    );
    assert_eq!(run.code, 36i32, "{err_7}");
    assert_eq!(
        run.launches(),
        [
            launch("build", "//deploy:prod", &[]),
            launch("run", "//deploy:prod", &[]),
        ]
    );
    assert_eq!(out_2, "");
    assert_eq!(
        stderr_diagnostics(&err_7),
        [("disk_low", disk_low(&harness).as_str())]
    );
    let mut harness_2 = harness_with_deploy("deploy-build-36", "True|release|None|True");
    harness_2.free_disk_bytes = Some(1 << 20i32);
    let mut err_8 = Vec::new();
    let run_2 = harness_2.probe_streams(&inv, &[Some(36i32)], &mut Vec::new(), &mut err_8);
    let err_6 = String::from_utf8(err_8).expect("stderr");
    assert_eq!(run_2.code, 36i32, "{err_6}");
    assert_eq!(run_2.launches(), [launch("build", "//deploy:prod", &[])]);
    assert_eq!(
        stderr_diagnostics(&err_6),
        [
            ("disk_low", disk_low(&harness_2).as_str()),
            (
                "disk_full",
                format!(
                    "Bazel exited 36 with 1.0 MiB free at {}; the disk is full",
                    harness_2.workspace_guard.path().display()
                )
                .as_str()
            ),
        ]
    );
}

#[test]
fn deploy_with_a_report_is_pre_exec() {
    let args: Vec<String> = ["deploy", "//a:bin", "--report=sarif=a.sarif"]
        .iter()
        .map(ToString::to_string)
        .collect();
    let err = parse(&args).expect_err("deploy report must fail parse");
    assert_eq!(
        err.to_string(),
        r#"option "--report=sarif=a.sarif" is not supported by dx deploy: use it with dx build|check|coverage|license|lint|security|test|typecheck|watch"#
    );
}

#[test]
fn deploy_check_prints_the_sbom_package_count() {
    let harness = harness_with_deploy(
        "deploy-check-sbom",
        "True|release|None|True|||bazel-out/bin/d/app.spdx.json",
    );
    harness.write_source(
        "bazel-out/bin/d/app.spdx.json",
        r#"{"packages":[{"name":"a"},{"name":"b"}]}"#,
    );
    let (code, _, err) = harness.run(&["deploy", "//deploy:prod"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        err,
        format!(
            "Running deploy build for //deploy:prod\nSBOM of //deploy:prod: app.spdx.json 2 packages\n{}",
            dry_run("//deploy:prod", "")
        )
    );
    let harness_4 = harness_with_deploy(
        "deploy-check-badsbom",
        "True|release|None|True|||bazel-out/none/app.spdx.json",
    );
    let (_, _, err_4) = harness_4.run(&["deploy", "//deploy:prod"]);
    assert_eq!(
        err_4,
        format!(
            "Running deploy build for //deploy:prod\nSBOM of //deploy:prod: app.spdx.json is not a readable SPDX document\n{}",
            dry_run("//deploy:prod", "")
        )
    );
    let harness_3 = harness_with_deploy("deploy-check-nosbom", "True|release|None|True|1MB|stamp");
    let (_, _, err_3) = harness_3.run(&["deploy", "//deploy:prod"]);
    assert_eq!(
        err_3,
        format!(
            "Running deploy build for //deploy:prod\nSize of //deploy:prod: size unknown, stamp is missing (size_budget 1MB)\n{}",
            dry_run("//deploy:prod", "")
        )
    );
}

#[test]
fn deploy_check_prints_the_size_and_budget() {
    let harness = harness_with_deploy(
        "deploy-check-size",
        "True|release|None|True|1MB|bazel-out/bin/deploy/prod.size_budget",
    );
    harness.write_source(
        "bazel-out/bin/deploy/prod.size_budget",
        "2000000 of 1000000 bytes\n",
    );
    let (code, _, err) = harness.run(&["deploy", "//deploy:prod"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        err,
        format!(
            "Running deploy build for //deploy:prod\nSize of //deploy:prod: 2000000 of 1000000 bytes (size_budget 1MB)\n{}",
            dry_run("//deploy:prod", "")
        )
    );
    let harness_2 = harness_with_deploy("deploy-check-nosize", "True|release|None|True");
    let (_, _, err_2) = harness_2.run(&["deploy", "//deploy:prod"]);
    assert_eq!(
        err_2,
        format!(
            "Running deploy build for //deploy:prod\n{}",
            dry_run("//deploy:prod", "")
        )
    );
}

fn json_run(harness: &Harness, words: &[&str], codes: &[Option<i32>]) -> (i32, Vec<Value>, String) {
    let mut args = words.to_vec();
    args.push("--output=json");
    let run = harness.probe_with(&invocation(&args), codes);
    let events = json_events(&run.out);
    let finished = events.last().expect("a finished event");
    assert_eq!(finished["event"], "command_finished", "{events:?}");
    assert_eq!(finished["exit_code"], json!(run.code), "{events:?}");
    assert_eq!(events_of_kind(&events, "command_finished").len(), 1usize);
    (run.code, events, run.err)
}

#[test]
fn deploy_json_dry_run_names_the_publish_command() {
    let harness = harness_with_deploy("deploy-json-dry", "True|release|None|True|1MB|stamp");
    let (code, events, err) = json_run(
        &harness,
        &["deploy", "//deploy:prod"],
        &[Some(0i32), Some(0i32)],
    );
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        event_kinds(&events),
        [
            "command_started",
            "operation",
            "notice",
            "notice",
            "command_finished"
        ]
    );
    assert_eq!(events[0]["mode"], "check");
    assert_eq!(events[1]["scope"], json!(["//deploy:prod"]));
    assert_eq!(events[2]["code"], "deploy_size");
    assert_eq!(events[3]["code"], "deploy_dry_run");
    assert_eq!(
        events[3]["related_command"],
        "dx deploy --apply //deploy:prod"
    );
    assert_eq!(events[3]["correlation"], events[1]["correlation"]);
}

#[test]
fn deploy_json_reports_a_publish_and_its_failure() {
    let words = ["deploy", "--apply", "//deploy:prod"];
    let harness = harness_with_deploy("deploy-json-apply", "True|release|None|True");
    let (code, events, err) = json_run(&harness, &words, &[Some(0i32), Some(0i32)]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        event_kinds(&events),
        ["command_started", "operation", "command_finished"]
    );
    assert_eq!(events[0]["mode"], "default");
    let failing = harness_with_deploy("deploy-json-fail", "True|release|None|True");
    let (exit, failed, _) = json_run(&failing, &words, &[Some(0i32), Some(7i32)]);
    assert_eq!(exit, 7i32);
    let error = event(&failed, "error");
    assert_eq!(error["code"], "application_failed");
    assert_eq!(error["exit_code"], json!(7i32));
    assert_eq!(
        error["correlation"],
        event(&failed, "operation")["correlation"]
    );
}

#[test]
fn deploy_json_reports_a_failed_build() {
    let harness = harness_with_deploy("deploy-json-build", "True|release|None|True");
    let (code, events, _) = json_run(&harness, &["deploy", "//deploy:prod"], &[Some(1i32)]);
    assert_eq!(code, 1i32);
    let error = event(&events, "error");
    assert_eq!(error["code"], "bazel_failed");
    assert_eq!(error["exit_code"], json!(1i32));
}

#[test]
fn deploy_json_pattern_names_the_target_that_failed_and_runs_the_rest() {
    let harness = harness_with_queries(
        "deploy-json-pattern",
        vec![
            deploy_query_output("//deploy:a\n//deploy:b\n"),
            deploy_query_output("False|NONE|NONE|False"),
            deploy_query_output("True|release|None|True"),
        ],
    );
    harness.write_source("vendor/BUILD.bazel", "# dx:exclude\n");
    let (code, events, _) = json_run(&harness, &["deploy", "//..."], &[Some(0i32), Some(0i32)]);
    assert_eq!(code, 2i32);
    let operations = events_of_kind(&events, "operation");
    let scopes: Vec<&Value> = operations.iter().map(|found| &found["scope"]).collect();
    assert_eq!(scopes, [&json!(["//deploy:a"]), &json!(["//deploy:b"])]);
    let error = event(&events, "error");
    assert_eq!(error["code"], "not_deployable");
    assert_eq!(error["correlation"], operations[0]["correlation"]);
    let notice = event(&events, "notice");
    assert_eq!(notice["code"], "deploy_dry_run");
    assert_eq!(notice["correlation"], operations[1]["correlation"]);
}

#[test]
fn deploy_json_pattern_reports_packages_that_do_not_load() {
    let harness = harness_with_queries(
        "deploy-json-partial",
        vec![QueryResult {
            code: Some(3),
            stderr: b"ERROR: /w/broken/BUILD.bazel:1:1: name 'x' is not defined\n".to_vec(),
            stdout: Vec::new(),
        }],
    );
    let (code, events, _) = json_run(&harness, &["deploy", "//..."], &[]);
    assert_eq!(code, 1i32);
    assert_eq!(event(&events, "notice")["code"], "no_release_deployments");
    let error = event(&events, "error");
    assert_eq!(error["code"], "query_failed");
    assert!(
        error.to_string().contains("name 'x' is not defined"),
        "{error}"
    );
    assert_eq!(error["truncated"], json!(false), "{error}");
}
