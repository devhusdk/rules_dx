use std::fs;

use super::test_reports_shared_tests::{
    MINIMAL_TEST_XML, evidence_run, gap, junit_file, junit_report, suite_names,
};
use super::test_support::{
    Harness, event_codes, json_events, test_result_line, write_bep_artifact,
};

#[test]
fn junit_file_report_succeeds() {
    let harness = Harness::new("test-junit");
    let uri = write_bep_artifact(&harness, "test.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_116 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_116.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}");
    assert!(out.contains("Wrote junit report to out.xml."));
    let report = junit_file(&harness_116, "out.xml");
    assert_eq!(
        report.name.as_ref().map(quick_junit::XmlString::as_str),
        Some("dx")
    );
    assert_eq!(suite_names(&report), ["//a:t"]);
}

#[test]
fn stdout_report_owns_stdout() {
    let harness = Harness::new("test-stdout");
    let uri = write_bep_artifact(&harness, "test-stdout.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_115 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_115.run(&["test", "--output=text", "--report=junit=-"]);
    assert_eq!(code, 0i32);
    assert_eq!(suite_names(&junit_report(&out)), ["//a:t"]);
    assert!(!out.contains("Running test"), "{out}");
}

#[test]
fn missing_artifacts_are_incomplete() {
    let harness = Harness {
        raw_bep: Some(vec![String::from(
            "{\"id\": {\"testResult\": {\"label\": \"//a:t\"}}, \"testResult\": {\"status\": \"PASSED\"}}",
        )]),
        ..Harness::new("test-empty")
    };
    let run = evidence_run(&harness, &["test"]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, [gap("//a:t", 1, "missing")]);
}

#[test]
fn preserves_bazel_failure_code() {
    let harness = Harness::new("test-bazel-fails");
    let uri = write_bep_artifact(&harness, "fail.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_114 = Harness {
        bazel_code: 4,
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, _, _) = harness_114.run(&["test", "--output=text"]);
    assert_eq!(code, 4i32);
}

#[test]
fn of_a_workspace_without_tests_passes() {
    let harness = Harness {
        bazel_code: 4,
        raw_bep: Some(Vec::new()),
        ..Harness::new("test-no-tests-workspace")
    };
    harness.query.script_stdout("");
    let (code, out, err) = harness.run(&["test", "--output=text", "//..."]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        err.contains("dx: the workspace has no test targets"),
        "{err}"
    );
    assert!(!err.contains("no_tests"), "{err}");
    assert!(!err.contains("incomplete_results"), "{err}");
}

#[test]
fn of_a_workspace_without_tests_reports_a_notice_in_json() {
    let harness = Harness {
        bazel_code: 4,
        raw_bep: Some(Vec::new()),
        ..Harness::new("test-no-tests-workspace-json")
    };
    harness.query.script_stdout("");
    let (code, out, err) = harness.run(&["test", "--output=json", "//..."]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        event_codes(&json_events(&out)),
        ["workspace_without_tests"],
        "{out}"
    );
}

#[test]
fn of_a_workspace_without_tests_still_writes_the_reports() {
    let harness = Harness {
        bazel_code: 4,
        raw_bep: Some(Vec::new()),
        ..Harness::new("test-no-tests-reports")
    };
    harness.query.script_stdout("");
    fs::write(harness.workspace.join("out.xml"), "stale").expect("stale report");
    let (code, out, err) = harness.run(&[
        "test",
        "--output=text",
        "--report=junit=out.xml",
        "--report=results=r.json",
        "//...",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        suite_names(&junit_file(&harness, "out.xml")),
        Vec::<String>::new()
    );
    let results: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(harness.workspace.join("r.json")).expect("results report"),
    )
    .expect("results json");
    assert_eq!(results["results"], serde_json::json!([]));
}

fn every_test_filtered(name: &str) -> Harness {
    let harness = Harness {
        bazel_code: 4,
        raw_bep: Some(Vec::new()),
        ..Harness::new(name)
    };
    harness.query.script_stdout("//a:t\n");
    harness
}

#[test]
fn of_a_filter_that_removes_every_test_fails() {
    let harness = every_test_filtered("test-all-filtered");
    let (code, out, err) = harness.run(&["test", "--output=text", "//..."]);
    assert_eq!(code, 4i32, "{out}{err}");
    assert!(
        err.contains("dx: no_tests: a test filter removed every test"),
        "{err}"
    );
}

#[test]
fn of_a_filter_that_removes_every_test_reports_an_error_in_json() {
    let harness = every_test_filtered("test-all-filtered-json");
    let (code, out, err) = harness.run(&["test", "--output=json", "//..."]);
    assert_eq!(code, 4i32, "{out}{err}");
    assert_eq!(event_codes(&json_events(&out)), ["no_tests"], "{out}");
    assert_eq!(
        json_events(&out)
            .iter()
            .find(|event| event["event"] == "command_finished")
            .map(|event| event["results_complete"].clone()),
        Some(serde_json::json!(true)),
        "{out}"
    );
}

#[test]
fn of_a_workspace_that_cannot_be_queried_does_not_pass() {
    let harness = Harness {
        bazel_code: 4,
        raw_bep: Some(Vec::new()),
        ..Harness::new("test-no-tests-unqueried")
    };
    harness.query.script_failure(7, "ERROR: broken");
    let (code, out, err) = harness.run(&["test", "--output=text", "//..."]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(!err.contains("has no test targets"), "{err}");
}
