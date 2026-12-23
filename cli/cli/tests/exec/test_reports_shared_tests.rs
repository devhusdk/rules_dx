use super::test_support::{
    Harness, events_of_kind, json_events, write_bep_artifact, write_manifest_sources,
};
use quick_junit::{NonSuccessKind, Report, TestCaseStatus};
use std::fs;

pub(super) const MINIMAL_TEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"><testcase name="passes" classname="c" time="0.1"/></testsuite></testsuites>"#;

pub(super) const MINIMAL_LCOV: &str = "SF:src/a.py\nDA:1,1\nend_of_record\n";

pub(super) const HALF_LCOV: &str = "SF:src/a.py\nDA:1,1\nDA:2,0\nend_of_record\n";

pub(super) const SOURCES_ASPECT: &str =
    "//core/quality:coverage_sources.bzl%dx_coverage_sources_aspect";

pub(super) const PY_SOURCES: &str = "v2 cell linux_x86_64\nprod source src/a.py\n";

pub(super) const MIXED_TEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"><testcase name="passes" classname="c" time="0.1"/><testcase name="fails" classname="c" time="0.2"><failure message="m">t</failure></testcase><testcase name="errors" classname="c" time="0.3"><error message="e">t</error></testcase><testcase name="skips" classname="c" time="0"><skipped message="s"/></testcase></testsuite></testsuites>"#;

fn missing_path(name: &str) -> String {
    if cfg!(windows) {
        format!("C:/nonexistent/{name}")
    } else {
        format!("/nonexistent/{name}")
    }
}

pub(super) fn missing_uri(name: &str) -> String {
    format!("file:///{}", missing_path(name).trim_start_matches('/'))
}

pub(super) fn missing_uri_error(name: &str) -> String {
    fs::read(missing_path(name))
        .expect_err("a missing file")
        .to_string()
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

pub(super) type Verdict = (String, u64, u64, Option<u64>);

pub(super) type Problem = (String, String, String);

pub(super) struct EvidenceRun {
    pub(super) code: i32,
    pub(super) errors: Vec<String>,
    pub(super) gaps: Vec<(String, u64, String)>,
    pub(super) verdicts: Vec<Verdict>,
    pub(super) reports: Vec<String>,
    pub(super) problems: Vec<Problem>,
    pub(super) out: String,
}

impl EvidenceRun {
    pub(super) fn problems_coded(&self, code: &str) -> Vec<(&str, &str)> {
        self.problems
            .iter()
            .filter(|(_, problem_code, _)| problem_code == code)
            .map(|(kind, _, message)| (kind.as_str(), message.as_str()))
            .collect()
    }
}

pub(super) fn coverage_run(harness: &Harness, extra: &[&str]) -> EvidenceRun {
    let mut argv = vec!["coverage"];
    argv.extend_from_slice(extra);
    evidence_run(harness, &argv)
}

pub(super) fn evidence_run(harness: &Harness, words: &[&str]) -> EvidenceRun {
    let mut argv = words.to_vec();
    argv.push("--output=json");
    let (code, out, _) = harness.run(&argv);
    let events = json_events(&out);
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    let errors = events_of_kind(&events, "error")
        .into_iter()
        .map(|error| text(&error["code"]))
        .collect();
    let gaps = events_of_kind(&events, "test_outcome")
        .into_iter()
        .filter(|outcome| outcome["evidence_complete"] == false)
        .flat_map(|outcome| {
            let artifacts = outcome["artifacts"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            artifacts.into_iter().map(move |(kind, _)| {
                (
                    text(&outcome["target"]),
                    outcome["attempt"].as_u64().unwrap_or_default(),
                    kind,
                )
            })
        })
        .collect();
    let verdicts = events_of_kind(&events, "coverage")
        .into_iter()
        .map(|coverage| {
            (
                text(&coverage["result"]),
                coverage["covered_lines"].as_u64().unwrap_or_default(),
                coverage["eligible_lines"].as_u64().unwrap_or_default(),
                coverage["minimum"].as_u64(),
            )
        })
        .collect();
    let reports = events_of_kind(&events, "report")
        .into_iter()
        .map(|report| text(&report["format"]))
        .collect();
    let problems = events
        .iter()
        .filter(|event| event["event"] == "error" || event["severity"] == "warning")
        .map(|event| {
            let kind = if event["event"] == "error" {
                "error"
            } else {
                "warning"
            };
            (
                kind.to_owned(),
                text(&event["code"]),
                text(&event["message"]),
            )
        })
        .collect();
    EvidenceRun {
        code,
        errors,
        gaps,
        verdicts,
        reports,
        problems,
        out,
    }
}

pub(super) fn gap(target: &str, attempt: u64, kind: &str) -> (String, u64, String) {
    (target.to_owned(), attempt, kind.to_owned())
}

pub(super) fn verdict(result: &str, covered: u64, eligible: u64, minimum: Option<u64>) -> Verdict {
    (result.to_owned(), covered, eligible, minimum)
}
