use super::test_reports_shared_tests::{
    MINIMAL_LCOV, MINIMAL_TEST_XML, junit_file, missing_uri, suite_names,
};
use super::test_support::{
    Harness, TestResultArgs, event, events_of_kind, json_events, next_steps,
    test_flaky_summary_line, test_result_full_line, test_result_identity_line, test_result_line,
    write_bep_artifact,
};
use std::fs;

#[test]
fn single_missing_xml_fails_when_bazel_passed() {
    let harness = Harness::new("test-partial-missing");
    let raw = (0i32..4i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("test.xml"),
                    write_bep_artifact(
                        &harness,
                        &format!("strict-ok-{index}.xml"),
                        MINIMAL_TEST_XML.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    lines.push(test_result_line(
        "//a:missing",
        &[(String::from("test.xml"), missing_uri("strict-missing.xml"))],
    ));
    let harness_39 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, out, _) = harness_39.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 4i32, "failed": 0i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    let missing = outcomes
        .iter()
        .find(|outcome| outcome["target"] == serde_json::json!("//a:missing"))
        .expect("missing target outcome");
    assert_eq!(missing["evidence_complete"], serde_json::json!(false));
    assert_eq!(missing["artifacts"]["missing"], serde_json::json!(1i32));
    let incomplete = events_of_kind(&events, "error")
        .into_iter()
        .filter(|error| error["code"] == serde_json::json!("incomplete_results"))
        .count();
    assert_eq!(incomplete, 1, "{out}");
    let finished = event(&events, "command_finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
}

#[test]
fn missing_xml_reports_text_failure() {
    let harness = Harness::new("test-strict-text");
    let raw = (0i32..4i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("test.xml"),
                    write_bep_artifact(
                        &harness,
                        &format!("strict-text-ok-{index}.xml"),
                        MINIMAL_TEST_XML.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    lines.push(test_result_line(
        "//a:missing",
        &[(
            String::from("test.xml"),
            missing_uri("strict-text-missing.xml"),
        )],
    ));
    let harness_38 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_38.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
}

#[test]
fn complete_run_passes() {
    let harness = Harness::new("test-strict-complete");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_37 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, _, err) = harness_37.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("incomplete_results"), "{err}");
    assert_eq!(suite_names(&junit_file(&harness_37, "out.xml")), ["//a:t"]);
}

#[test]
fn failed_build_preserves_code_and_reports_outcomes() {
    let harness = Harness::new("test-outcome-bazelfail");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_36 = Harness {
        bazel_code: 4,
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_36.run(&["test", "--output=json"]);
    assert_eq!(code, 4i32, "{out}");
    let events = json_events(&out);
    assert!(events_of_kind(&events, "test_outcome").is_empty(), "{out}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    let failed: Vec<_> = events_of_kind(&events, "error")
        .into_iter()
        .filter(|error| error["code"] == serde_json::json!("bazel_failed"))
        .collect();
    assert_eq!(failed.len(), 1, "{out}");
    assert_eq!(failed[0]["cause"], serde_json::json!("bazel"), "{out}");
    assert_eq!(failed[0]["exit_code"], serde_json::json!(4i32), "{out}");
    assert_eq!(failed[0]["phase"], serde_json::json!("execute"), "{out}");
    let finished = event(&events, "command_finished");
    assert_eq!(finished["exit_code"], serde_json::json!(4i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
}

#[test]
fn label_pattern_without_tests_reports_no_tests() {
    let harness = Harness {
        bazel_code: 4,
        ..Harness::new("test-no-tests-pattern")
    };
    fs::create_dir_all(harness.workspace.join("a")).expect("mkdir");
    fs::write(harness.workspace.join("a/BUILD.bazel"), "").expect("build");
    let (code, out, err) = harness.run(&["test", "--output=json", "//a/..."]);
    assert_eq!(code, 4i32, "{out}{err}");
    let events = json_events(&out);
    assert!(
        errors_with_code(&events, "bazel_failed").is_empty(),
        "{out}"
    );
    let statuses: Vec<&serde_json::Value> = errors_with_code(&events, "no_tests")
        .into_iter()
        .map(|error| &error["exit_code"])
        .collect();
    assert_eq!(statuses, [&serde_json::json!(4i32)], "{out}");
    assert_eq!(
        next_steps(&err),
        ["check the target or path scope and run the command again."],
        "{err}"
    );
    assert_eq!(
        event(&events, "command_finished")["exit_code"],
        serde_json::json!(4i32)
    );
}

fn failing_run(name: &str, statuses: &[&str]) -> (i32, String, String) {
    let harness = Harness::new(name);
    let lines = statuses
        .iter()
        .enumerate()
        .map(|(index, status)| {
            let uri = write_bep_artifact(
                &harness,
                &format!("{index}.xml"),
                MINIMAL_TEST_XML.as_bytes(),
            );
            test_result_full_line(&TestResultArgs {
                label: &format!("//a:t{index}"),
                run: 1,
                shard: 1,
                attempt: 1,
                status,
                configuration: None,
                cached: None,
                duration_millis: None,
                entries: &[(String::from("test.xml"), uri)],
            })
        })
        .collect();
    let harness_35 = Harness {
        bazel_code: 3,
        raw_bep: Some(lines),
        ..harness
    };
    harness_35.run(&["test", "--output=json"])
}

fn errors_with_code<'input>(
    events: &'input [serde_json::Value],
    code: &str,
) -> Vec<&'input serde_json::Value> {
    events_of_kind(events, "error")
        .into_iter()
        .filter(|error| error["code"] == serde_json::json!(code))
        .collect()
}

#[test]
fn failing_tests_emit_tests_failed_with_counts() {
    let (code, out, err) = failing_run("test-tests-failed", &["PASSED", "FAILED"]);
    assert_eq!(code, 3i32, "{out}{err}");
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(
        errors[0]["code"],
        serde_json::json!("tests_failed"),
        "{out}"
    );
    assert_eq!(errors[0]["cause"], serde_json::json!("test"), "{out}");
    assert_eq!(errors[0]["exit_code"], serde_json::json!(3i32), "{out}");
    assert_eq!(errors[0]["phase"], serde_json::json!("execute"), "{out}");
    assert_eq!(
        errors[0]["message"],
        serde_json::json!("1 test failed; read the test_outcome events"),
        "{out}"
    );
    assert!(
        errors_with_code(&events, "bazel_failed").is_empty(),
        "{out}"
    );
    assert!(!out.contains("dx status"), "{out}");
    assert!(err.is_empty(), "{err}");
    let finished = event(&events, "command_finished");
    assert_eq!(
        finished["tests"],
        serde_json::json!({"passed": 1i32, "failed": 1i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    assert_eq!(finished["exit_code"], serde_json::json!(3i32));
}

fn attempts_run(
    name: &str,
    attempts: &[(&str, u32, &str)],
    flaky: &[&str],
) -> (i32, String, String) {
    let harness = Harness::new(name);
    let mut lines: Vec<String> = attempts
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let uri = write_bep_artifact(
                &harness,
                &format!("{index}.xml"),
                MINIMAL_TEST_XML.as_bytes(),
            );
            test_result_full_line(&TestResultArgs {
                label: entry.0,
                run: 1,
                shard: 1,
                attempt: entry.1,
                status: entry.2,
                configuration: None,
                cached: Some(false),
                duration_millis: None,
                entries: &[(String::from("test.xml"), uri)],
            })
        })
        .collect();
    lines.extend(flaky.iter().map(|label| test_flaky_summary_line(label)));
    let harness_34 = Harness {
        bazel_code: 3,
        raw_bep: Some(lines),
        ..harness
    };
    harness_34.run(&["test", "--output=json"])
}

#[test]
fn flaky_target_with_real_failure_counts_one_failure() {
    let (code, out, err) = attempts_run(
        "test-flaky-and-failed",
        &[
            ("//a:t", 1, "FAILED"),
            ("//a:t", 2, "PASSED"),
            ("//b:t", 1, "FAILED"),
        ],
        &["//a:t"],
    );
    assert_eq!(code, 3i32, "{out}{err}");
    let events = json_events(&out);
    let errors = errors_with_code(&events, "tests_failed");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(
        errors[0]["message"],
        serde_json::json!("1 test failed; read the test_outcome events"),
        "{out}"
    );
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 1i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 3, "{out}");
    let finals: Vec<(String, u64, Option<serde_json::Value>)> = outcomes
        .iter()
        .map(|outcome| {
            (
                outcome["target"].as_str().expect("target").to_owned(),
                outcome["attempt"].as_u64().expect("attempt"),
                outcome.get("final").cloned(),
            )
        })
        .collect();
    assert!(
        finals.contains(&("//a:t".to_owned(), 1, Some(serde_json::json!(false)))),
        "{out}"
    );
    assert!(finals.contains(&("//a:t".to_owned(), 2, None)), "{out}");
    assert!(finals.contains(&("//b:t".to_owned(), 1, None)), "{out}");
    assert_eq!(final_failures(&outcomes), 1, "{out}");
    assert!(err.is_empty(), "{err}");
}

fn final_failures(outcomes: &[&serde_json::Value]) -> usize {
    outcomes
        .iter()
        .filter(|outcome| outcome["status"] == "failed" && outcome.get("final").is_none())
        .count()
}

#[test]
fn retried_failure_counts_once() {
    let (code, out, err) = attempts_run(
        "test-retried-failure",
        &[
            ("//a:t", 1, "FAILED"),
            ("//a:t", 2, "FAILED"),
            ("//a:t", 3, "FAILED"),
        ],
        &[],
    );
    assert_eq!(code, 3i32, "{out}{err}");
    let events = json_events(&out);
    let errors = errors_with_code(&events, "tests_failed");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(
        errors[0]["message"],
        serde_json::json!("1 test failed; read the test_outcome events"),
        "{out}"
    );
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 0i32, "failed": 1i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 3, "{out}");
    for outcome in &outcomes {
        let expected = if outcome["attempt"] == 3i32 {
            None
        } else {
            Some(&serde_json::json!(false))
        };
        assert_eq!(outcome.get("final"), expected, "{out}");
    }
    assert_eq!(final_failures(&outcomes), 1, "{out}");
}

#[test]
fn every_failed_test_still_reports_counts() {
    let (code, out, _) = failing_run("test-all-failed", &["FAILED", "TIMEOUT"]);
    assert_eq!(code, 3i32, "{out}");
    let events = json_events(&out);
    let failed = errors_with_code(&events, "tests_failed");
    assert_eq!(failed.len(), 1, "{out}");
    assert_eq!(
        failed[0]["message"],
        serde_json::json!("2 tests failed; read the test_outcome events"),
        "{out}"
    );
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 0i32, "failed": 2i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
}

#[test]
fn exit_three_without_failed_results_keeps_bazel_failed() {
    let (code, out, _) = failing_run("test-exit-three-passed", &["PASSED"]);
    assert_eq!(code, 3i32, "{out}");
    let events = json_events(&out);
    assert!(
        errors_with_code(&events, "tests_failed").is_empty(),
        "{out}"
    );
    let failed = errors_with_code(&events, "bazel_failed");
    assert_eq!(failed.len(), 1, "{out}");
    assert_eq!(failed[0]["cause"], serde_json::json!("bazel"), "{out}");
    assert_eq!(failed[0]["exit_code"], serde_json::json!(3i32), "{out}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
}

#[test]
fn server_crash_reports_server_crashed() {
    let harness = Harness::new("test-server-crash");
    let uri = write_bep_artifact(&harness, "0.xml", MINIMAL_TEST_XML.as_bytes());
    let line = test_result_full_line(&TestResultArgs {
        label: "//a:t0",
        run: 1,
        shard: 1,
        attempt: 1,
        status: "PASSED",
        configuration: None,
        cached: None,
        duration_millis: None,
        entries: &[(String::from("test.xml"), uri)],
    });
    let harness_33 = Harness {
        bazel_code: 37,
        raw_bep: Some(vec![line]),
        ..harness
    };
    let (code, out, _) = harness_33.run(&["test", "--output=json", "//a:t0"]);
    assert_eq!(code, 37i32, "{out}");
    let events = json_events(&out);
    let crashed = errors_with_code(&events, "server_crashed");
    assert_eq!(crashed.len(), 1, "{out}");
    assert_eq!(crashed[0]["cause"], serde_json::json!("host"), "{out}");
    assert!(
        errors_with_code(&events, "bazel_failed").is_empty(),
        "{out}"
    );
}

#[test]
fn signalled_run_emits_no_test_outcome() {
    let mut harness = Harness::new("test-outcome-signalled");
    harness.signalled = true;
    let (code, out, err) = harness.run(&["test", "--output=json"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(
        events_of_kind(&json_events(&out), "test_outcome").is_empty(),
        "{out}"
    );
}

#[test]
fn coverage_outcomes_mark_only_final_attempt_evidence() {
    let harness = Harness::new("cov-outcome-retry");
    let final_uri = write_bep_artifact(&harness, "final.dat", MINIMAL_LCOV.as_bytes());
    let harness_32 = Harness {
        raw_bep: Some(vec![
            test_result_identity_line(
                "//a:t",
                1,
                1,
                1,
                &[(String::from("test.lcov"), missing_uri("cov-attempt1.dat"))],
            ),
            test_result_identity_line("//a:t", 1, 1, 2, &[(String::from("test.lcov"), final_uri)]),
        ]),
        ..harness
    };
    let (code, out, _) =
        harness_32.run(&["coverage", "--output=json", "--report=results=res.json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    assert!(events_of_kind(&events, "test_outcome").is_empty(), "{out}");
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    let results: serde_json::Value = serde_json::from_slice(
        &fs::read(harness_32.workspace.join("res.json")).expect("results report"),
    )
    .expect("results json");
    let entries = results["results"].as_array().expect("results");
    assert_eq!(entries.len(), 1, "{results}");
    assert_eq!(entries[0]["attempt"], serde_json::json!(2i32));
    assert!(entries[0].get("artifacts").is_none(), "{results}");
    assert!(entries[0].get("final").is_none(), "{results}");
}

#[test]
fn coverage_retry_in_one_configuration_keeps_the_other_configuration() {
    let harness = Harness::new("cov-outcome-configurations");
    let entries = [(
        String::from("test.lcov"),
        write_bep_artifact(&harness, "final.dat", MINIMAL_LCOV.as_bytes()),
    )];
    let line = |configuration, attempt| {
        test_result_full_line(&TestResultArgs {
            attempt,
            cached: None,
            configuration: Some(configuration),
            duration_millis: None,
            entries: &entries,
            label: "//a:t",
            run: 1,
            shard: 1,
            status: "PASSED",
        })
    };
    let lines = vec![line("retried", 2), line("first", 1)];
    let harness = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, out, _) = harness.run(&["coverage", "--output=json", "--report=results=res.json"]);
    assert_eq!(code, 0i32, "{out}");
    let results: serde_json::Value = serde_json::from_slice(
        &fs::read(harness.workspace.join("res.json")).expect("results report"),
    )
    .expect("results json");
    let attempts: Vec<u64> = results["results"]
        .as_array()
        .expect("results")
        .iter()
        .filter_map(|entry| entry["attempt"].as_u64())
        .collect();
    assert_eq!(attempts, [1u64, 2u64], "{results}");
}
