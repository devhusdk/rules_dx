use crate::test_support::Harness;
use dx_cli_testing::{
    build_metrics_line, event_codes, event_kinds, finished_actions, finished_event, json_events,
    test_result_line, write_bep_artifact,
};
use dx_exec_core::common::print_actions;
use dx_output::OutputMode;
use std::fs;
use std::path::PathBuf;

#[test]
fn workflow_bad_report_is_pre_exec() {
    let harness = Harness::new("wf-bad-report");
    let (code, _, err) = harness.run(&["build", "--report=junit=a.xml"]);
    assert_eq!(code, 2i32, "{err}");
}

#[test]
fn workflow_bad_scope_is_pre_exec() {
    let harness = Harness::new("wf-bad-scope");
    let (code, _, err) = harness.run(&["build", "nope.py"]);
    assert_eq!(code, 2i32, "{err}");
}

#[test]
fn workflow_conflicting_option_is_pre_exec() {
    let harness = Harness::new("wf-conflict");
    let (code, _, err) = harness.run(&["build", "--", "--home_rc"]);
    assert_eq!(code, 2i32, "{err}");
}

#[test]
fn workflow_non_utf8_bep_is_operational() {
    let mut harness = Harness::new("wf-nonutf8");
    harness.temp = PathBuf::from(dx_test_scratch::non_utf8_name("", ""));
    let (code, _, err) = harness.run(&["build", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("unreadable_bep"), "{err}");
}

#[test]
fn build_json_reports_action_counts() {
    let mut harness = Harness::new("wf-build-actions");
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(finished_actions(&out), None, "{out}");
    harness.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
    let (second_code, second_out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(second_code, 0i32, "{second_out}");
    assert_eq!(
        finished_actions(&second_out),
        Some(
            serde_json::json!({"created": 10i32, "executed": 4i32, "cache_hits": {"disk": 2i32, "remote": 3i32, "local": 5i32}, "processes": {"total": 9i32, "by_kind": {"disk cache hit": 2i32, "linux-sandbox": 4i32, "remote cache hit": 3i32}}})
        )
    );
}

#[test]
fn build_text_prints_the_process_summary() {
    let mut harness = Harness::new("wf-build-processes");
    harness.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
    let (code, _, err) = harness.run(&["build", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    let mut printed = Vec::new();
    print_actions(
        OutputMode::Text { quiet: false },
        &harness.actions,
        &mut printed,
    );
    let text = String::from_utf8(printed).expect("utf8");
    assert!(
        text.starts_with(
            "dx: 9 processes: 2 disk cache hit, 3 remote cache hit, 4 linux-sandbox.\n"
        ),
        "{text}"
    );
    let mut quiet = Vec::new();
    print_actions(
        OutputMode::Text { quiet: true },
        &harness.actions,
        &mut quiet,
    );
    assert!(quiet.is_empty(), "{quiet:?}");
}

#[test]
fn json_reports_action_counts() {
    let harness = Harness::new("wf-test-actions");
    let uri = write_bep_artifact(
        &harness,
        "test.xml",
        br#"<testsuites><testsuite name="s"><testcase name="passes" classname="c"/></testsuite></testsuites>"#,
    );
    let mut counted = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = counted.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(finished_actions(&out), None, "{out}");
    counted.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
    let (second_code, second_out, _) = counted.run(&["test", "--output=json"]);
    assert_eq!(second_code, 0i32, "{second_out}");
    assert_eq!(
        finished_actions(&second_out),
        Some(
            serde_json::json!({"created": 10i32, "executed": 4i32, "cache_hits": {"disk": 2i32, "remote": 3i32, "local": 5i32}, "processes": {"total": 9i32, "by_kind": {"disk cache hit": 2i32, "linux-sandbox": 4i32, "remote cache hit": 3i32}}})
        )
    );
}

#[test]
fn workflow_json_lifecycle_and_build_status() {
    let harness = Harness::new("wf-json");
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    assert_eq!(event_kinds(&events)[0], "command_started", "{out}");
    assert_eq!(finished_event(&events)["exit_code"], 0i32, "{out}");
}

#[test]
fn workflow_json_removes_stale_default_results_before_an_early_failure() {
    let mut harness = Harness::new("wf-stale-results");
    let stale = harness.workspace.join(".cache/dx/results.json");
    fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
    fs::write(&stale, "stale").expect("stale results");
    harness.io_error = true;
    let (code, out, _) = harness.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(event_codes(&json_events(&out)), ["launch_failed"], "{out}");
    assert!(!stale.exists(), "stale results must not survive: {out}");
}

#[test]
fn workflow_json_removes_stale_default_results_before_a_report_error() {
    for (name, report_args) in [
        (
            "wf-stale-dup",
            &["--report=junit=a.xml", "--report=junit=a.xml"][..],
        ),
        ("wf-stale-bogus", &["--report=bogus=x"][..]),
    ] {
        let harness = Harness::new(name);
        let stale = harness.workspace.join(".cache/dx/results.json");
        fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
        fs::write(&stale, "stale").expect("stale results");
        let mut args = vec!["test", "--output=json"];
        args.extend_from_slice(report_args);
        let (code, out, _) = harness.run(&args);
        assert_eq!(code, 2i32, "{name}: {out}");
        assert!(
            !stale.exists(),
            "{name}: stale results must not survive: {out}"
        );
    }
}

#[test]
fn workflow_json_keeps_default_results_when_a_results_report_is_requested() {
    let mut harness = Harness::new("wf-keep-results");
    let stale = harness.workspace.join(".cache/dx/results.json");
    fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
    fs::write(&stale, "stale").expect("stale results");
    harness.io_error = true;
    let (code, out, _) = harness.run(&["test", "--output=json", "--report=results=r.json"]);
    assert_eq!(code, 1i32, "{out}");
    assert!(
        stale.exists(),
        "results report run must keep the file: {out}"
    );
    let (second_code, second_out, _) =
        harness.run(&["test", "--output=json", "--report=results=-"]);
    assert_eq!(second_code, 2i32, "{second_out}");
    assert!(
        stale.exists(),
        "stdout results report must keep the file: {second_out}"
    );
}

#[test]
fn workflow_json_build_keeps_stale_results_on_a_report_error() {
    let harness = Harness::new("wf-build-keep-results");
    let stale = harness.workspace.join(".cache/dx/results.json");
    fs::create_dir_all(stale.parent().expect("parent")).expect("dx dir");
    fs::write(&stale, "stale").expect("stale results");
    let (code, out, _) = harness.run(&["build", "--output=json", "--report=bogus=x"]);
    assert_eq!(code, 2i32, "{out}");
    assert!(stale.exists(), "build must keep the file: {out}");
}

#[test]
fn workflow_launch_failure_is_operational() {
    let mut harness = Harness::new("wf-launch");
    harness.io_error = true;
    let (code, _, err) = harness.run(&["build", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("launch_failed"), "{err}");
}

#[test]
fn workflow_signalled_is_operational() {
    let mut harness = Harness::new("wf-signal");
    harness.signalled = true;
    let (code, _, err) = harness.run(&["build", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("bazel_signalled"), "{err}");
}

#[test]
fn a_test_run_that_reports_no_result_fails() {
    let harness = Harness {
        raw_bep: Some(Vec::new()),
        ..Harness::new("wf-no-results")
    };
    let (code, _, err) = harness.run(&["test"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
}
