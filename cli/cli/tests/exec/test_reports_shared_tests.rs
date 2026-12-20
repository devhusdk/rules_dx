use super::test_support::{Harness, write_bep_artifact, write_manifest_sources};
use quick_junit::{NonSuccessKind, Report, TestCaseStatus};
use std::fs;

pub(super) const MINIMAL_TEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"><testcase name="passes" classname="c" time="0.1"/></testsuite></testsuites>"#;

pub(super) const MINIMAL_LCOV: &str = "SF:src/a.py\nDA:1,1\nend_of_record\n";

pub(super) const HALF_LCOV: &str = "SF:src/a.py\nDA:1,1\nDA:2,0\nend_of_record\n";

pub(super) const SOURCES_ASPECT: &str =
    "//core/quality:coverage_sources.bzl%dx_coverage_sources_aspect";

pub(super) const PY_SOURCES: &str = "v2 cell linux_x86_64\nprod source src/a.py\n";

pub(super) const MIXED_TEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"><testcase name="passes" classname="c" time="0.1"/><testcase name="fails" classname="c" time="0.2"><failure message="m">t</failure></testcase><testcase name="errors" classname="c" time="0.3"><error message="e">t</error></testcase><testcase name="skips" classname="c" time="0"><skipped message="s"/></testcase></testsuite></testsuites>"#;

pub(super) fn missing_uri(name: &str) -> String {
    if cfg!(windows) {
        format!("file:///C:/nonexistent/{name}")
    } else {
        format!("file:///nonexistent/{name}")
    }
}

pub(super) fn with_sources(harness: Harness, manifest: &str) -> Harness {
    write_manifest_sources(&harness, manifest);
    let uri = write_bep_artifact(&harness, "sources.txt", manifest.as_bytes());
    let mut lines = vec![
        sources_set("s1", &uri),
        sources_completed("//a:lib", true, "s1"),
    ];
    lines.extend(harness.raw_bep.clone().unwrap_or_default());
    Harness {
        raw_bep: Some(lines),
        ..harness
    }
}

pub(super) fn sources_completed(label: &str, success: bool, set: &str) -> String {
    let mut completed = serde_json::json!({"success": success});
    if success {
        completed["outputGroup"] =
            serde_json::json!([{"name": "dx_coverage_sources", "fileSets": [{"id": set}]}]);
    }
    serde_json::json!({
        "id": {"targetCompleted": {"label": label, "aspect": SOURCES_ASPECT}},
        "completed": completed,
    })
    .to_string()
}

pub(super) fn sources_set(set: &str, uri: &str) -> String {
    serde_json::json!({
        "id": {"namedSet": {"id": set}},
        "namedSetOfFiles": {"files": [{"name": "lib.dx_coverage_sources.txt", "uri": uri}]},
    })
    .to_string()
}

pub(super) fn owning_a(mut harness: Harness) -> Harness {
    write_manifest_sources(&harness, "prod source src/a.py\n");
    let uri = write_bep_artifact(
        &harness,
        "sources.txt",
        b"v2 cell linux_x86_64\nprod source src/a.py\n",
    );
    let lines = [
        sources_set("s1", &uri),
        sources_completed("//a:lib", true, "s1"),
    ];
    if let Some(bep) = harness.raw_bep.as_mut() {
        drop(bep.splice(0..0, lines));
    }
    harness
}

pub(super) fn completed_line(label: &str, children: &[serde_json::Value]) -> String {
    serde_json::json!({
        "id": {"targetCompleted": {"label": label}},
        "completed": {"success": true},
        "children": children,
    })
    .to_string()
}

pub(super) fn summary_line(label: &str, status: &str) -> String {
    serde_json::json!({
        "id": {"testSummary": {"label": label}},
        "testSummary": {"overallStatus": status},
    })
    .to_string()
}

pub(super) fn junit_report(text: &str) -> Report {
    Report::deserialize_from_str(text)
        .unwrap_or_else(|error| panic!("junit report: {error}\n{text}"))
}

pub(super) fn junit_file(harness: &Harness, name: &str) -> Report {
    junit_report(&fs::read_to_string(harness.workspace.join(name)).expect("junit report"))
}

pub(super) fn suite_names(report: &Report) -> Vec<&str> {
    report
        .test_suites
        .iter()
        .map(|suite| suite.name.as_str())
        .collect()
}

pub(super) fn case_names(report: &Report) -> Vec<&str> {
    report
        .test_suites
        .iter()
        .flat_map(|suite| &suite.test_cases)
        .map(|case| case.name.as_str())
        .collect()
}

pub(super) fn infrastructure_detail(report: &Report) -> &str {
    let suite = report
        .test_suites
        .iter()
        .find(|suite| suite.name.as_str() == "dx.infrastructure")
        .expect("a dx.infrastructure suite");
    let [case] = suite.test_cases.as_slice() else {
        panic!("one infrastructure case: {suite:?}");
    };
    assert_eq!(case.name.as_str(), "incomplete_results");
    let TestCaseStatus::NonSuccess {
        kind: NonSuccessKind::Error,
        message: Some(message),
        description: Some(description),
        ..
    } = &case.status
    else {
        panic!("the infrastructure case is an error: {case:?}");
    };
    assert_eq!(message.as_str(), "incomplete_results");
    description.as_str()
}
