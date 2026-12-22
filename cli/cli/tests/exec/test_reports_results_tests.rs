use super::test_reports_shared_tests::{
    MINIMAL_LCOV, MINIMAL_TEST_XML, MIXED_TEST_XML, infrastructure_detail, junit_file, suite_names,
};
use super::test_support::{
    Harness, TestResultArgs, event, events_of_kind, json_events, test_result_full_line,
    test_result_identity_line, test_result_line, write_bep_artifact,
};
use core::fmt::Write as _;
use dx_exec_test_reports::{CASE_EVENT_LIMIT, CASE_MESSAGE_LIMIT};
use std::fs;

const MIXED_CASES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"><testcase name="passes" classname="c"/><testcase name="fails" classname="c"><failure message="expected 1">trace</failure></testcase><testcase name="errs" classname="c"><error>panic text</error></testcase><testcase name="ignored" classname="c"><skipped message="not on linux"/></testcase></testsuite></testsuites>"#;

#[test]
fn a_result_without_xml_beside_one_with_xml_is_incomplete() {
    let harness = Harness::new("test-mixed-xml");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_31 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:ok", &[(String::from("test.xml"), uri)]),
            test_result_line("//b:bare", &[]),
        ]),
        ..harness
    };
    let (code, out, err) = harness_31.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
            err.contains(
                "dx: incomplete_results: test.xml for //b:bare (run 1, shard 1, attempt 1) was not reported"
            ),
            "{err}"
        );
    let junit = junit_file(&harness_31, "out.xml");
    assert_eq!(suite_names(&junit), ["//a:ok", "dx.infrastructure"]);
    assert_eq!(
        infrastructure_detail(&junit),
        "test.xml for //b:bare (run 1, shard 1, attempt 1) was not reported"
    );
    let (code_6, out_4, _) = harness_31.run(&["test", "--output=json", "--report=junit=out.xml"]);
    assert_eq!(code_6, 1i32, "{out_4}");
    let events = json_events(&out_4);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out_4}");
    assert_eq!(outcomes[0]["target"], serde_json::json!("//b:bare"));
    assert_eq!(outcomes[0]["evidence_complete"], serde_json::json!(false));
    assert_eq!(outcomes[0]["artifacts"]["missing"], serde_json::json!(1i32));
    assert_eq!(
        event(&events, "report")["results_complete"],
        serde_json::json!(false)
    );
    let finished = event(&events, "command_finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
    let incomplete = events_of_kind(&events, "error")
        .into_iter()
        .filter(|error| error["code"] == "incomplete_results")
        .count();
    assert_eq!(incomplete, 1, "{out_4}");
}

#[test]
fn readable_reports_emit_each_case_with_its_identity() {
    let harness = Harness::new("test-cases");
    let uri = write_bep_artifact(&harness, "cases.xml", MIXED_CASES_XML.as_bytes());
    let harness_30 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 2,
            attempt: 1,
            status: "FAILED",
            configuration: Some("cfg1"),
            cached: Some(true),
            duration_millis: Some(40),
            entries: &[(String::from("test.xml"), uri)],
        })]),
        ..harness
    };
    let (code, out, _) = harness_30.run(&["test", "--output=json", "--report=results=res.json"]);
    assert_eq!(code, 3i32, "{out}");
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    assert_eq!(outcome["target"], serde_json::json!("//a:t"));
    assert_eq!(outcome["configuration"], serde_json::json!("cfg1"));
    assert_eq!(outcome["shard"], serde_json::json!(2i32));
    assert_eq!(outcome["cached"], serde_json::json!(true));
    assert_eq!(outcome["cases_total"], serde_json::json!(4i32));
    assert_eq!(outcome["cases_failed"], serde_json::json!(1i32));
    assert_eq!(outcome["cases_error"], serde_json::json!(1i32));
    assert_eq!(outcome["cases_skipped"], serde_json::json!(1i32));
    assert_eq!(
        outcome["failing_cases"],
        serde_json::json!([
            {"classname": "c", "name": "fails", "outcome": "failed", "message": "expected 1"},
            {"classname": "c", "name": "errs", "outcome": "error", "message": "panic text"},
        ])
    );
    let document: serde_json::Value = serde_json::from_slice(
        &fs::read(harness_30.workspace.join("res.json")).expect("results report"),
    )
    .expect("results json");
    let entries = document["results"].as_array().expect("results");
    assert_eq!(entries.len(), 1, "{document}");
    let named: Vec<(&str, &str)> = entries[0]["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| {
            (
                case["name"].as_str().expect("name"),
                case["outcome"].as_str().expect("outcome"),
            )
        })
        .collect();
    assert_eq!(
        named,
        vec![
            ("passes", "passed"),
            ("fails", "failed"),
            ("errs", "error"),
            ("ignored", "skipped"),
        ]
    );
    let reports = events_of_kind(&events, "report");
    assert_eq!(reports[0]["format"], serde_json::json!("results"));
    assert_eq!(reports[0]["path"], serde_json::json!("res.json"));
}

fn failing_result_files(harness: &Harness, with_xml: bool) -> Vec<(String, String)> {
    let mut files = vec![(
        String::from("test.lcov"),
        write_bep_artifact(harness, "coverage.dat", MINIMAL_LCOV.as_bytes()),
    )];
    if with_xml {
        files.push((
            String::from("test.xml"),
            write_bep_artifact(harness, "cases.xml", MIXED_CASES_XML.as_bytes()),
        ));
    }
    files.push((
        String::from("test.log"),
        write_bep_artifact(harness, "test.log", b"first\nboom happened\n"),
    ));
    files.push((
        String::from("test.outputs__outputs.zip"),
        write_bep_artifact(harness, "outputs.zip", b"zip"),
    ));
    files
}

#[test]
fn failing_outcome_carries_log_path_and_tail() {
    let harness = Harness::new("test-failing-log");
    let files = failing_result_files(&harness, true);
    let harness_29 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &files,
        })]),
        ..harness
    };
    let (_, out, _) = harness_29.run(&["test", "--output=json"]);
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    assert!(outcome["log_path"].as_str().is_some(), "{out}");
    assert!(
        outcome["outputs_path"]
            .as_str()
            .expect("outputs")
            .ends_with("outputs.zip"),
        "{out}"
    );
    assert!(
        outcome["log_tail"]
            .as_str()
            .expect("tail")
            .contains("boom happened"),
        "{out}"
    );
}

#[test]
fn text_mode_names_failing_cases_and_log() {
    let harness = Harness::new("test-failing-text");
    let files = failing_result_files(&harness, true);
    let harness_28 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &files,
        })]),
        ..harness
    };
    let (_, _, err) = harness_28.run(&["test", "--output=text"]);
    let line = err
        .lines()
        .find(|line| line.starts_with("dx: failed: //a:t: fails, errs"))
        .unwrap_or_else(|| panic!("{err}"));
    assert!(
        line.contains("(log: ") && line.contains("test.log)"),
        "{line}"
    );
}

#[test]
fn coverage_failing_outcome_carries_failing_cases_and_log() {
    let harness = Harness::new("cov-failing-cases");
    let files = failing_result_files(&harness, true);
    let harness_27 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &files,
        })]),
        ..harness
    };
    let (_, out, _) = harness_27.run(&["coverage", "--output=json"]);
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    let failing = outcome["failing_cases"].as_array().expect("failing");
    let names: Vec<&str> = failing
        .iter()
        .map(|case| case["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["fails", "errs"], "{out}");
    assert!(outcome["log_path"].as_str().is_some(), "{out}");
    assert!(
        outcome["log_tail"]
            .as_str()
            .expect("tail")
            .contains("boom happened"),
        "{out}"
    );
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(true),
        "{out}"
    );
}

#[test]
fn coverage_failing_outcome_without_test_xml_stays_complete() {
    let harness = Harness::new("cov-failing-no-xml");
    let files = failing_result_files(&harness, false);
    let harness_26 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &files,
        })]),
        ..harness
    };
    let (_, out, _) = harness_26.run(&["coverage", "--output=json"]);
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    assert!(outcome.get("failing_cases").is_none(), "{out}");
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(true),
        "{out}"
    );
}

#[test]
fn passed_count_is_per_run_and_shard() {
    let harness = Harness::new("test-count-unit");
    let mut lines = Vec::new();
    let xml = vec![(
        String::from("test.xml"),
        write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes()),
    )];
    for run in 1..=2 {
        for shard in 1..=2 {
            let attempt_two = run == 1 && shard == 1;
            if attempt_two {
                lines.push(test_result_full_line(&TestResultArgs {
                    label: "//a:t",
                    run,
                    shard,
                    attempt: 1,
                    status: "FAILED",
                    configuration: None,
                    cached: None,
                    duration_millis: None,
                    entries: &xml,
                }));
                lines.push(test_result_full_line(&TestResultArgs {
                    label: "//a:t",
                    run,
                    shard,
                    attempt: 2,
                    status: "PASSED",
                    configuration: None,
                    cached: None,
                    duration_millis: None,
                    entries: &xml,
                }));
            } else {
                lines.push(test_result_identity_line("//a:t", run, shard, 1, &xml));
            }
        }
    }
    let harness_25 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (_, out, _) = harness_25.run(&["test", "--output=json", "--report=results=res.json"]);
    let events = json_events(&out);
    let tests = &event(&events, "command_finished")["tests"];
    assert_eq!(tests["passed"], serde_json::json!(4i32), "{out}");
    assert_eq!(tests["failed"], serde_json::json!(0i32), "{out}");
    let results: serde_json::Value = serde_json::from_slice(
        &fs::read(harness_25.workspace.join("res.json")).expect("results report"),
    )
    .expect("results json");
    let passed = results["results"]
        .as_array()
        .expect("results")
        .iter()
        .filter(|entry| entry["bazel_status"] == "PASSED" && entry["final"] != false)
        .count();
    assert_eq!(passed, 4, "{results}");
}

#[test]
fn failing_case_past_the_case_limit_is_still_reported() {
    let harness = Harness::new("test-late-failure");
    let mut xml = String::from("<testsuites><testsuite name=\"s\">");
    for index in 0i32..1500i32 {
        write!(xml, "<testcase name=\"case{index}\"/>").expect("write");
    }
    xml.push_str("<testcase name=\"late\"><failure message=\"late boom\"/></testcase>");
    xml.push_str("</testsuite></testsuites>");
    let uri = write_bep_artifact(&harness, "late.xml", xml.as_bytes());
    let harness_24 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &[(String::from("test.xml"), uri)],
        })]),
        ..harness
    };
    let (_, out, _) = harness_24.run(&["test", "--output=json"]);
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    let failing = outcome["failing_cases"].as_array().expect("failing");
    assert_eq!(failing.len(), 1, "{out}");
    assert_eq!(failing[0]["name"], serde_json::json!("late"));
}

#[test]
fn default_results_report_failure_fails_the_run() {
    let harness = Harness::new("test-results-default-blocked");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_23 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    fs::create_dir_all(harness_23.workspace.join(".cache/dx/results.json")).expect("block");
    let (code, out, _) = harness_23.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    assert!(
        events.iter().any(|event| event["code"] == "report_failed"),
        "{out}"
    );
    let finished = events.last().expect("command_finished");
    assert_eq!(finished["event"], "command_finished", "{out}");
    assert_eq!(finished["results_complete"], false, "{out}");
}

#[test]
fn default_results_report_failure_keeps_the_bazel_code() {
    let harness = Harness::new("test-results-default-blocked-bazel");
    let uri = write_bep_artifact(&harness, "bad.xml", MIXED_TEST_XML.as_bytes());
    let harness_22 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &[(String::from("test.xml"), uri)],
        })]),
        ..harness
    };
    fs::create_dir_all(harness_22.workspace.join(".cache/dx/results.json")).expect("block");
    let (code, out, _) = harness_22.run(&["test", "--output=json"]);
    assert_eq!(code, 3i32, "{out}");
    let events = json_events(&out);
    let finished = events.last().expect("command_finished");
    assert_eq!(finished["results_complete"], false, "{out}");
}

#[test]
fn results_document_run_id_matches_command_finished() {
    let harness = Harness::new("test-results-run-id");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_21 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_21.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let finished = events.last().expect("command_finished");
    let run_id = finished["run_id"].as_str().expect("run_id in event");
    let file = fs::read_to_string(harness_21.workspace.join(".cache/dx/results.json"))
        .expect("results file");
    let document: serde_json::Value = serde_json::from_str(&file).expect("json");
    assert_eq!(document["run_id"], run_id);
    assert_eq!(document["record_version"], 1i32);
}

#[test]
fn explicit_results_report_carries_the_run_id() {
    let harness = Harness::new("test-results-run-id-explicit");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_20 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_20.run(&[
        "test",
        "--output=json",
        "--report",
        "results=elsewhere.json",
    ]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let finished = events.last().expect("command_finished");
    let run_id = finished["run_id"].as_str().expect("run_id in event");
    let file =
        fs::read_to_string(harness_20.workspace.join("elsewhere.json")).expect("results file");
    let document: serde_json::Value = serde_json::from_str(&file).expect("json");
    assert_eq!(document["run_id"], run_id);
    assert!(!harness_20.workspace.join(".cache/dx/results.json").exists());
}

#[test]
fn case_detail_is_bounded_and_says_so() {
    let harness = Harness::new("test-case-bounds");
    let long = "\u{e9}".repeat(CASE_MESSAGE_LIMIT.max(dx_output::EVENT_MESSAGE_LIMIT));
    let mut xml = String::from("<testsuites><testsuite name=\"s\">");
    write!(
        xml,
        "<testcase name=\"long\"><failure message=\"{long}\"/></testcase>"
    )
    .expect("write");
    for index in 0..CASE_EVENT_LIMIT {
        write!(xml, "<testcase name=\"case{index}\"/>").expect("write");
    }
    xml.push_str("</testsuite></testsuites>");
    let uri = write_bep_artifact(&harness, "many.xml", xml.as_bytes());
    let harness_19 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &[(String::from("test.xml"), uri)],
        })]),
        ..harness
    };
    let (_, out, _) = harness_19.run(&["test", "--output=json", "--report=results=res.json"]);
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    assert_eq!(outcome["cases_total"], CASE_EVENT_LIMIT + 1);
    let failing = outcome["failing_cases"].as_array().expect("failing");
    assert_eq!(failing.len(), 1);
    let message = failing[0]["message"].as_str().expect("message");
    assert_eq!(message.len(), dx_output::EVENT_MESSAGE_LIMIT);
    assert!(message.chars().all(|ch| ch == '\u{e9}'));
    assert!(outcome.get("failing_cases_omitted").is_none(), "{out}");
    let document: serde_json::Value = serde_json::from_slice(
        &fs::read(harness_19.workspace.join("res.json")).expect("results report"),
    )
    .expect("results json");
    let cases = document["results"][0]["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), CASE_EVENT_LIMIT);
    assert_eq!(
        document["results"][0]["cases_omitted"],
        serde_json::json!(1i32)
    );
    assert_eq!(
        cases[0]["message"].as_str().expect("message").len(),
        CASE_MESSAGE_LIMIT
    );
}
