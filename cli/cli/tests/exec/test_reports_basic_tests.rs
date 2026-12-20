use super::test_reports_shared_tests::MINIMAL_TEST_XML;
use super::test_support::{
    Harness, event_codes, json_events, test_result_line, write_bep_artifact,
};
use std::fs;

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
    let document = fs::read(harness_116.workspace.join("out.xml")).expect("junit");
    let text = String::from_utf8(document).expect("utf8");
    assert!(text.contains("<testsuites name=\"dx\""), "{text}");
    assert!(text.contains("<testsuite name=\"//a:t\""), "{text}");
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
    assert!(out.contains("<testsuites name=\"dx\""), "{out}");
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
    let (code, _, err) = harness.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32);
    assert!(err.contains("incomplete_results"), "{err}");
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
    let (code, out, err) = harness.run(&["test", "--output=json", "//..."]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        event_codes(&json_events(&out)),
        ["workspace_without_tests"],
        "{out}"
    );
}
