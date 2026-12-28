use crate::test_support::Harness;
use dx_cli_testing::{
    TestResultArgs, invocation, test_result_full_line, test_result_line, write_bep_artifact,
};
use dx_error::code::ErrorCode;
use dx_plan::args;
use dx_plan::args::AGENT_QUIET_FLAGS;
use dx_testing::cli;

#[test]
fn fetch_runs_one_bazel_fetch_and_keeps_its_exit_code() {
    for code in [0i32, 37i32] {
        let harness = Harness::new("fetch-exit");
        let run = harness.probe_with(&invocation(&["fetch"]), &[Some(code)]);
        assert_eq!(run.code, code, "{run:?}");
        assert_eq!(run.argv.len(), 1, "{run:?}");
        assert!(run.argv[0].contains(&"fetch".to_owned()), "{run:?}");
    }
}

#[test]
fn fetch_with_a_vendor_directory_runs_bazel_vendor_into_it() {
    for (flag, dir) in [
        ("--vendor", "--vendor_dir=vendor_src"),
        ("--vendor=third_party/v", "--vendor_dir=third_party/v"),
    ] {
        let harness = Harness::new("fetch-vendor");
        let run = harness.probe_with(&invocation(&["fetch", flag]), &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{run:?}");
        assert_eq!(run.argv.len(), 1, "{run:?}");
        for word in ["vendor", dir] {
            assert!(run.argv[0].contains(&word.to_owned()), "{word}: {run:?}");
        }
        assert!(!run.argv[0].contains(&"fetch".to_owned()), "{run:?}");
    }
}

#[test]
fn workflow_phase_reports_test_completeness() {
    let harness = Harness::new("workflow-phase-build");
    let inv = args::apply_here(
        &invocation(&["build", "--output=text"]),
        &harness.workspace,
        &harness.cwd,
    )
    .expect("resolve workspace");
    let runner = harness.runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let phase = super::execute_workflow_phase(&inv, harness.env(&runner, &mut out, &mut err));
    assert_eq!(phase, (0i32, false, false));

    let fresh = Harness::new("workflow-phase-test");
    let uri = write_bep_artifact(
        &fresh,
        "test.xml",
        br#"<testsuites><testsuite name="s"><testcase name="passes" classname="c"/></testsuite></testsuites>"#,
    );
    let test_harness = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..fresh
    };
    let test_inv = args::apply_here(
        &invocation(&["test", "--output=text"]),
        &test_harness.workspace,
        &test_harness.cwd,
    )
    .expect("resolve workspace");
    let test_runner = test_harness.runner();
    let (mut test_out, mut test_err) = (Vec::new(), Vec::new());
    let test_phase = super::execute_workflow_phase(
        &test_inv,
        test_harness.env(&test_runner, &mut test_out, &mut test_err),
    );
    assert_eq!(test_phase, (0i32, true, false));
}

#[test]
fn build_server_crash_reports_server_crashed() {
    let harness = Harness {
        bazel_code: 37,
        ..Harness::new("build-crash")
    };
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 37i32, "{out}");
    let events = cli::json_events(&out);
    assert_eq!(cli::event_codes(&events), ["server_crashed"], "{out}");
    assert_eq!(cli::event(&events, "error")["cause"], "host", "{out}");
}

#[test]
fn build_preserves_bazel_status_verbatim() {
    let harness = Harness::new("build-ok");
    let (code, out, _) = harness.run(&["build", "--output=text"]);
    assert_eq!(code, 0i32);
    assert!(out.contains("Running build for //..."), "{out}");
    let failing = Harness {
        bazel_code: 3,
        ..Harness::new("build-fails")
    };
    let (exit, _, err) = failing.run(&["build", "--output=text"]);
    assert_eq!(exit, 3i32);
    assert!(
        err.ends_with(&format!("{}\n", ErrorCode::BazelFailed.next())),
        "{err}"
    );
}

#[test]
fn agent_json_runs_pass_quiet_flags_before_the_callers_options() {
    let harness = Harness::new("agent-quiet");
    let mut inv = invocation(&["test", "--output=json", "--", "--jobs=2"]);
    inv.agent = true;
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    let argv = &run.argv[0];
    let quiet = argv
        .iter()
        .position(|arg| arg == "--show_progress_rate_limit=60")
        .expect("quiet flag");
    let jobs = argv.iter().position(|arg| arg == "--jobs=2").expect("jobs");
    assert!(quiet < jobs, "{argv:?}");
    for flag in AGENT_QUIET_FLAGS {
        assert!(argv.contains(&flag.to_owned()), "{flag}: {argv:?}");
    }
    let plain = Harness::new("agent-off");
    let json_inv = invocation(&["test", "--output=json"]);
    let json_run = plain.probe_with(&json_inv, &[Some(0i32)]);
    assert!(!json_run.argv[0].contains(&"--show_progress_rate_limit=60".to_owned()));
    let mut text_inv = invocation(&["test", "--output=text"]);
    text_inv.agent = true;
    let text_run = plain.probe_with(&text_inv, &[Some(0i32)]);
    assert!(!text_run.argv[0].contains(&"--show_progress_rate_limit=60".to_owned()));
}

#[test]
fn agent_env_test_run_is_short_quiet_and_complete() {
    let env = |name: &str| (name == "CLAUDECODE").then(|| "1".to_owned());
    let inv = args::parse_with(&cli::strings(&["test", "//..."]), &env).expect("parse");
    let harness = Harness::new("agent-done");
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    for flag in AGENT_QUIET_FLAGS {
        assert!(
            run.argv[0].contains(&flag.to_owned()),
            "{flag}: {:?}",
            run.argv
        );
    }
    let ok_uri = write_bep_artifact(
        &harness,
        "ok.xml",
        br#"<testsuites><testsuite name="s"><testcase name="ok"/></testsuite></testsuites>"#,
    );
    let mut lines = Vec::new();
    for index in 0i32..200i32 {
        lines.push(test_result_line(
            &format!("//pkg:pass{index}"),
            &[(String::from("test.xml"), ok_uri.clone())],
        ));
    }
    let uri = write_bep_artifact(
        &harness,
        "fail.xml",
        br#"<testsuites><testsuite name="s"><testcase name="fails" classname="c"><failure message="boom">t</failure></testcase></testsuite></testsuites>"#,
    );
    lines.push(test_result_full_line(&TestResultArgs {
        label: "//pkg:bad",
        run: 1,
        shard: 1,
        attempt: 1,
        status: "FAILED",
        configuration: None,
        cached: None,
        duration_millis: None,
        entries: &[(String::from("test.xml"), uri)],
    }));
    let failing = Harness {
        bazel_code: 3,
        raw_bep: Some(lines),
        ..harness
    };
    let (_, out, err) = failing.execute_with(&inv, &failing.runner());
    assert!(out.lines().count() < 30, "{out}");
    assert!(err.is_empty(), "{err}");
    let events = cli::json_events(&out);
    let cases: Vec<&serde_json::Value> = cli::events_of_kind(&events, "test_outcome")
        .into_iter()
        .filter_map(|outcome| outcome["failing_cases"].as_array())
        .flatten()
        .collect();
    assert_eq!(cases.len(), 1, "{out}");
    assert_eq!(cases[0]["name"], "fails", "{out}");
    assert_eq!(cases[0]["message"], "boom", "{out}");
    assert!(failing.workspace.join(".cache/dx/results.json").is_file());
}
