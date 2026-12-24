use super::test_reports_shared_tests::{MINIMAL_LCOV, MINIMAL_TEST_XML, MIXED_TEST_XML};
use super::test_support::{
    Harness, TestResultArgs, event, events_of_kind, json_events, test_flaky_summary_line,
    test_result_full_line, test_result_line, write_bep_artifact,
};
use std::fs;

const EMPTY_TEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"></testsuite></testsuites>"#;

#[test]
fn outcomes_carry_bep_status_cache_and_timing() {
    let harness = Harness::new("test-outcome-meta");
    let ok_uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let cached_uri = write_bep_artifact(&harness, "cached.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_51 = Harness {
        raw_bep: Some(vec![
            test_result_full_line(&TestResultArgs {
                label: "//a:ok",
                run: 1,
                shard: 1,
                attempt: 1,
                status: "PASSED",
                configuration: Some("cfg-one"),
                cached: Some(false),
                duration_millis: Some(12),
                entries: &[(String::from("test.xml"), ok_uri)],
            }),
            test_result_full_line(&TestResultArgs {
                label: "//a:cached",
                run: 2,
                shard: 3,
                attempt: 1,
                status: "FAILED",
                configuration: None,
                cached: Some(true),
                duration_millis: None,
                entries: &[(String::from("test.xml"), cached_uri)],
            }),
        ]),
        ..harness
    };
    let (code, out, _) = harness_51.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["target"], serde_json::json!("//a:cached"));
    assert_eq!(outcomes[0]["outcome"], serde_json::json!("failed"));
    assert_eq!(outcomes[0]["cached"], serde_json::json!(true));
    assert_eq!(outcomes[0]["run"], serde_json::json!(2i32));
    assert_eq!(outcomes[0]["shard"], serde_json::json!(3i32));
    assert!(outcomes[0].get("configuration").is_none(), "{out}");
    assert!(outcomes[0].get("duration_millis").is_none(), "{out}");
    let finished_event = event(&events, "command_finished");
    assert_eq!(
        finished_event["tests"],
        serde_json::json!({"passed": 1i32, "failed": 1i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    assert_eq!(finished_event["exit_code"], serde_json::json!(0i32));
    assert_eq!(finished_event["results_complete"], serde_json::json!(true));
}

#[test]
fn the_passed_count_matches_the_results_report() {
    let harness = Harness::new("test-outcome-all-passed");
    let mut lines = Vec::new();
    for index in 0i32..3i32 {
        let uri = write_bep_artifact(
            &harness,
            &format!("cases-{index}.xml"),
            MINIMAL_TEST_XML.as_bytes(),
        );
        lines.push(test_result_line(
            &format!("//rust:compile_test{index}"),
            &[(String::from("test.xml"), uri)],
        ));
    }
    for index in 0i32..4i32 {
        let uri = write_bep_artifact(
            &harness,
            &format!("empty-{index}.xml"),
            EMPTY_TEST_XML.as_bytes(),
        );
        lines.push(test_result_line(
            &format!("//go:generation_test{index}"),
            &[(String::from("test.xml"), uri)],
        ));
    }
    let harness_50 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, out, _) = harness_50.run(&["test", "--output=json", "--report=results=res.json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert!(outcomes.is_empty(), "{out}");
    let results: serde_json::Value = serde_json::from_slice(
        &fs::read(harness_50.workspace.join("res.json")).expect("results report"),
    )
    .expect("results json");
    let entries = results["results"].as_array().expect("results");
    assert_eq!(entries.len(), 7, "{results}");
    assert!(
        entries
            .iter()
            .all(|entry| entry["bazel_status"] == "PASSED"),
        "{results}"
    );
    let no_cases = entries
        .iter()
        .filter(|entry| entry["outcome"] == "no_cases")
        .count();
    assert_eq!(no_cases, 4, "{results}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 7i32, "failed": 0i32, "cached": 0i32, "no_cases": 4i32, "skipped": 0i32})
    );
}

#[test]
fn outcome_counts_cases_by_severity() {
    let harness = Harness::new("test-outcome-cases");
    let uri = write_bep_artifact(&harness, "mixed.xml", MIXED_TEST_XML.as_bytes());
    let harness_49 = Harness {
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
    let (code, out, _) = harness_49.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["outcome"], serde_json::json!("failed"));
    assert_eq!(outcomes[0]["cases_total"], serde_json::json!(4i32));
    assert_eq!(outcomes[0]["cases_failed"], serde_json::json!(1i32));
    assert_eq!(outcomes[0]["cases_error"], serde_json::json!(1i32));
    assert_eq!(outcomes[0]["cases_skipped"], serde_json::json!(1i32));
    assert!(outcomes[0].get("artifacts").is_none(), "{out}");
    assert!(outcomes[0].get("evidence_complete").is_none(), "{out}");
    let failing = outcomes[0]["failing_cases"].as_array().expect("failing");
    let names: Vec<_> = failing.iter().map(|case| case["name"].clone()).collect();
    assert_eq!(
        names,
        vec![serde_json::json!("fails"), serde_json::json!("errors")]
    );
}

#[test]
fn flaky_result_reports_passed_after_retry() {
    let harness = Harness::new("test-outcome-flaky");
    let first_uri = write_bep_artifact(&harness, "first.xml", MINIMAL_TEST_XML.as_bytes());
    let retry_uri = write_bep_artifact(&harness, "retry.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_48 = Harness {
        raw_bep: Some(vec![
            test_result_full_line(&TestResultArgs {
                label: "//a:t",
                run: 1,
                shard: 1,
                attempt: 1,
                status: "FAILED",
                configuration: None,
                cached: Some(false),
                duration_millis: None,
                entries: &[(String::from("test.xml"), first_uri)],
            }),
            test_result_full_line(&TestResultArgs {
                label: "//a:t",
                run: 1,
                shard: 1,
                attempt: 2,
                status: "FLAKY",
                configuration: None,
                cached: Some(false),
                duration_millis: None,
                entries: &[(String::from("test.xml"), retry_uri)],
            }),
        ]),
        ..harness
    };
    let (code, out, _) = harness_48.run(&["test", "--output=json", "--report=results=res.json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 2, "{out}");
    assert_eq!(outcomes[0]["outcome"], serde_json::json!("failed"));
    assert_eq!(outcomes[0]["attempt"], serde_json::json!(1i32));
    assert_eq!(outcomes[0]["final"], serde_json::json!(false), "{out}");
    assert_eq!(
        outcomes[1]["outcome"],
        serde_json::json!("passed_after_retry")
    );
    assert_eq!(outcomes[1]["attempt"], serde_json::json!(2i32));
    assert!(outcomes[1].get("final").is_none(), "{out}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    let read_results = || -> serde_json::Value {
        serde_json::from_slice(
            &fs::read(harness_48.workspace.join("res.json")).expect("results report"),
        )
        .expect("results json")
    };
    let results = read_results();
    let entries = results["results"].as_array().expect("results");
    assert_eq!(entries.len(), 2, "{results}");
    assert_eq!(entries[0]["attempt"], serde_json::json!(1i32));
    assert_eq!(entries[0]["final"], serde_json::json!(false), "{results}");
    assert_eq!(entries[1]["attempt"], serde_json::json!(2i32));
    assert!(entries[1].get("final").is_none(), "{results}");
    let (code_7, out_5, err) =
        harness_48.run(&["test", "--output=text", "--report=results=res.json"]);
    assert_eq!(code_7, 0i32, "{out_5}{err}");
    let results_2 = read_results();
    let entries_2 = results_2["results"].as_array().expect("results");
    assert_eq!(entries_2.len(), 2, "{results_2}");
    assert_eq!(entries_2[0]["attempt"], serde_json::json!(1i32));
    assert_eq!(
        entries_2[0]["final"],
        serde_json::json!(false),
        "{results_2}"
    );
    assert!(entries_2[1].get("final").is_none(), "{results_2}");
}

#[test]
fn flaky_summary_marks_retried_pass_distinctly() {
    let harness = Harness::new("test-summary-flaky");
    let first_uri = write_bep_artifact(&harness, "first.xml", MINIMAL_TEST_XML.as_bytes());
    let retry_uri = write_bep_artifact(&harness, "retry.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_47 = Harness {
        raw_bep: Some(vec![
            test_result_full_line(&TestResultArgs {
                label: "//a:t",
                run: 1,
                shard: 1,
                attempt: 1,
                status: "FAILED",
                configuration: None,
                cached: Some(false),
                duration_millis: None,
                entries: &[(String::from("test.xml"), first_uri)],
            }),
            test_result_full_line(&TestResultArgs {
                label: "//a:t",
                run: 1,
                shard: 1,
                attempt: 2,
                status: "PASSED",
                configuration: None,
                cached: Some(false),
                duration_millis: None,
                entries: &[(String::from("test.xml"), retry_uri)],
            }),
            test_flaky_summary_line("//a:t"),
        ]),
        ..harness
    };
    let (code, out, _) = harness_47.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 2, "{out}");
    assert_eq!(outcomes[0]["outcome"], serde_json::json!("failed"));
    assert_eq!(outcomes[0]["attempt"], serde_json::json!(1i32));
    assert_eq!(
        outcomes[1]["outcome"],
        serde_json::json!("passed_after_retry")
    );
    assert_eq!(outcomes[1]["attempt"], serde_json::json!(2i32));
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
}

#[test]
fn flaky_success_is_visible_in_text_summary() {
    let harness = Harness::new("test-flaky-text");
    let first_uri = write_bep_artifact(&harness, "first.xml", MINIMAL_TEST_XML.as_bytes());
    let retry_uri = write_bep_artifact(&harness, "retry.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_46 = Harness {
        raw_bep: Some(vec![
            test_result_full_line(&TestResultArgs {
                label: "//a:t",
                run: 1,
                shard: 1,
                attempt: 1,
                status: "FAILED",
                configuration: None,
                cached: Some(false),
                duration_millis: None,
                entries: &[(String::from("test.xml"), first_uri)],
            }),
            test_result_full_line(&TestResultArgs {
                label: "//a:t",
                run: 1,
                shard: 1,
                attempt: 2,
                status: "PASSED",
                configuration: None,
                cached: Some(false),
                duration_millis: None,
                entries: &[(String::from("test.xml"), retry_uri)],
            }),
            test_flaky_summary_line("//a:t"),
        ]),
        ..harness
    };
    let (code, _, err) = harness_46.run(&["test", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains("dx: flaky success (passed after retry): //a:t (attempt 2)"),
        "{err}"
    );
}

#[test]
fn clean_pass_prints_no_flaky_summary() {
    let harness = Harness::new("test-clean-text");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_45 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, _, err) = harness_45.run(&["test", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("flaky success"), "{err}");
}

#[test]
fn flaky_summary_without_result_prints_no_attempt() {
    let harness = Harness {
        raw_bep: Some(vec![test_flaky_summary_line("//a:t")]),
        ..Harness::new("test-flaky-summary-only")
    };
    let (_, _, err) = harness.run(&["test", "--output=text"]);
    assert!(
        err.contains("dx: flaky success (passed after retry): //a:t\n"),
        "{err}"
    );
    assert!(!err.contains("(attempt"), "{err}");
}

#[test]
fn later_planned_report_event_is_incomplete_after_an_earlier_write_failure() {
    let harness = Harness::new("test-writefail-later");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_44 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_44.run(&[
        "test",
        "--output=json",
        "--report=results=missing-dir/r.json",
        "--report=junit=j.xml",
    ]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let reports = events_of_kind(&events, "report");
    assert_eq!(reports.len(), 1, "{out}");
    assert_eq!(reports[0]["format"], serde_json::json!("junit"), "{out}");
    assert_eq!(
        reports[0]["results_complete"],
        serde_json::json!(false),
        "{out}"
    );
}

#[test]
fn timeout_and_failure_outcomes_stay_distinct() {
    let harness = Harness::new("test-outcome-statuses");
    let timeout_uri = write_bep_artifact(&harness, "timeout.xml", MINIMAL_TEST_XML.as_bytes());
    let failed_uri = write_bep_artifact(&harness, "failed.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_43 = Harness {
        raw_bep: Some(vec![
            test_result_full_line(&TestResultArgs {
                label: "//a:slow",
                run: 1,
                shard: 1,
                attempt: 1,
                status: "TIMEOUT",
                configuration: None,
                cached: None,
                duration_millis: None,
                entries: &[(String::from("test.xml"), timeout_uri)],
            }),
            test_result_full_line(&TestResultArgs {
                label: "//a:bad",
                run: 1,
                shard: 1,
                attempt: 1,
                status: "FAILED",
                configuration: None,
                cached: None,
                duration_millis: None,
                entries: &[(String::from("test.xml"), failed_uri)],
            }),
        ]),
        ..harness
    };
    let (code, out, _) = harness_43.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 2, "{out}");
    assert_eq!(outcomes[0]["outcome"], serde_json::json!("failed"));
    assert_eq!(outcomes[1]["outcome"], serde_json::json!("timeout"));
    assert_eq!(outcomes[1]["bazel_status"], serde_json::json!("TIMEOUT"));
}

#[test]
fn missing_status_reports_unknown_outcome() {
    let harness = Harness::new("test-outcome-unknown");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let line = serde_json::json!({
        "id": {"testResult": {"label": "//a:t", "run": 1i32, "shard": 1i32, "attempt": 1i32}},
        "testResult": {"testActionOutput": [{"name": "test.xml", "uri": uri}]},
    })
    .to_string();
    let harness_42 = Harness {
        raw_bep: Some(vec![line]),
        ..harness
    };
    let (code, out, _) = harness_42.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["outcome"], serde_json::json!("unknown"));
    assert!(outcomes[0].get("bazel_status").is_none(), "{out}");
    assert!(outcomes[0].get("evidence_complete").is_none(), "{out}");
}

#[test]
fn zero_case_xml_reports_zero_counts() {
    let harness = Harness::new("test-outcome-zero");
    let uri = write_bep_artifact(&harness, "empty.xml", EMPTY_TEST_XML.as_bytes());
    let harness_41 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_41.run(&["test", "--output=json", "--report=results=res.json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    assert!(events_of_kind(&events, "test_outcome").is_empty(), "{out}");
    let results: serde_json::Value = serde_json::from_slice(
        &fs::read(harness_41.workspace.join("res.json")).expect("results report"),
    )
    .expect("results json");
    let entry = &results["results"][0];
    assert_eq!(entry["outcome"], serde_json::json!("no_cases"), "{results}");
    assert_eq!(entry["cases_total"], serde_json::json!(0i32), "{results}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 0i32, "no_cases": 1i32, "skipped": 0i32})
    );
}

#[test]
fn coverage_counts_the_cases_of_a_test_as_test_does() {
    let skipped_xml = r#"<testsuites><testsuite name="s"><testcase name="a"/><testcase name="b"><skipped/></testcase></testsuite></testsuites>"#;
    for (name, xml, code, outcome, total, skipped) in [
        ("none", EMPTY_TEST_XML, 0i32, "no_cases", Some(0i32), None),
        (
            "skipped",
            skipped_xml,
            0i32,
            "passed",
            Some(2i32),
            Some(1i32),
        ),
        ("broken", "no elements", 1i32, "passed", None, None),
    ] {
        for verb in ["test", "coverage"] {
            let harness = Harness::new(&format!("cases-{name}-{verb}"));
            let files = [
                (
                    String::from("test.lcov"),
                    write_bep_artifact(&harness, "coverage.dat", MINIMAL_LCOV.as_bytes()),
                ),
                (
                    String::from("test.xml"),
                    write_bep_artifact(&harness, "cases.xml", xml.as_bytes()),
                ),
            ];
            let harness_run = Harness {
                raw_bep: Some(vec![test_result_line("//a:t", &files)]),
                ..harness
            };
            let (got, out, _) =
                harness_run.run(&[verb, "--output=json", "--report=results=res.json"]);
            assert_eq!(got, code, "{name} {verb}: {out}");
            let report = fs::read(harness_run.workspace.join("res.json")).expect("results report");
            let results: serde_json::Value = serde_json::from_slice(&report).expect("results json");
            let entry = &results["results"][0];
            assert_eq!(entry["outcome"], outcome, "{name} {verb}: {results}");
            assert_eq!(
                entry["cases_total"],
                serde_json::json!(total),
                "{name} {verb}"
            );
            assert_eq!(
                entry["cases_skipped"],
                serde_json::json!(skipped),
                "{name} {verb}"
            );
        }
    }
}

#[test]
fn cached_no_cases_result_counts_cached_and_no_cases() {
    let harness = Harness::new("test-outcome-cached-zero");
    let uri = write_bep_artifact(&harness, "empty.xml", b"<testsuites></testsuites>");
    let harness_40 = Harness {
        raw_bep: Some(vec![test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "PASSED",
            configuration: None,
            cached: Some(true),
            duration_millis: None,
            entries: &[(String::from("test.xml"), uri)],
        })]),
        ..harness
    };
    let (code, out, _) = harness_40.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    assert!(events_of_kind(&events, "test_outcome").is_empty(), "{out}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 1i32, "no_cases": 1i32, "skipped": 0i32})
    );
}

#[test]
fn status_only_result_is_incomplete_evidence() {
    let harness = Harness {
        raw_bep: Some(vec![String::from(
            "{\"id\": {\"testResult\": {\"label\": \"//a:t\"}}, \"testResult\": {\"status\": \"PASSED\"}}",
        )]),
        ..Harness::new("test-outcome-nofile")
    };
    let (code, out, _) = harness.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["outcome"], serde_json::json!("passed"));
    assert_eq!(outcomes[0]["evidence_complete"], serde_json::json!(false));
    assert_eq!(outcomes[0]["artifacts"]["missing"], serde_json::json!(1i32));
    let finished = event(&events, "command_finished");
    assert_eq!(finished["results_complete"], serde_json::json!(false));
}
