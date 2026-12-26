use super::test_reports_shared_tests::{
    MINIMAL_LCOV, MINIMAL_TEST_XML, completed_line, summary_line,
};
use super::test_support::{
    Harness, dx_notes, event, events_of_kind, json_events, stderr_diagnostics, test_result_line,
    write_bep_artifact,
};

#[test]
fn an_announced_result_that_never_arrives_is_incomplete() {
    let harness = Harness::new("test-gap");
    let uri = write_bep_artifact(&harness, "shard1.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_18 = Harness {
        raw_bep: Some(vec![
            completed_line(
                "//a:t",
                &[
                    serde_json::json!({"testResult": {"label": "//a:t", "run": 1i32, "shard": 1i32, "attempt": 1i32}}),
                    serde_json::json!({"testResult": {"label": "//a:t", "run": 1i32, "shard": 2i32, "attempt": 1i32}}),
                ],
            ),
            test_result_line("//a:t", &[(String::from("test.xml"), uri)]),
        ]),
        ..harness
    };
    let (code, out, _) = harness_18.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["status"], serde_json::json!("not_reported"));
    assert_eq!(outcomes[0]["shard"], serde_json::json!(2i32));
    assert_eq!(outcomes[0]["evidence_complete"], serde_json::json!(false));
    assert!(outcomes[0].get("bazel_status").is_none(), "{out}");
    assert!(outcomes[0].get("cases_total").is_none(), "{out}");
    let error = events_of_kind(&events, "error")
        .into_iter()
        .find(|error| error["code"] == "incomplete_results")
        .expect("incomplete");
    assert_eq!(
        error["message"],
        serde_json::json!(
            "testResult for //a:t (run 1, shard 2, attempt 1) was announced but never reported"
        )
    );
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(false)
    );
}

#[test]
fn a_cancelled_result_keeps_the_bazel_code_and_its_cause() {
    let harness = Harness {
        bazel_code: 8,
        raw_bep: Some(vec![
            serde_json::json!({
                "id": {"testResult": {"label": "//a:t", "run": 1i32, "shard": 1i32, "attempt": 1i32}},
                "aborted": {"reason": "USER_INTERRUPTED"},
            })
            .to_string(),
        ]),
        ..Harness::new("test-cancelled")
    };
    let (code, out, _) = harness.run(&["test", "--output=json"]);
    assert_eq!(code, 8i32, "{out}");
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    assert_eq!(outcome["status"], serde_json::json!("cancelled"));
    assert_eq!(outcome["evidence_complete"], serde_json::json!(false));
    assert_eq!(
        event(&events, "command_finished")["exit_code"],
        serde_json::json!(8i32)
    );
}

#[test]
fn a_stream_without_bazels_last_event_is_incomplete() {
    let harness = Harness::new("test-unterminated");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_17 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        unterminated_bep: true,
        ..harness
    };
    let (code, _, err) = harness_17.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: incomplete_results: build events ended before Bazel's last event"),
        "{err}"
    );
    let (code_5, out, _) = harness_17.run(&["test", "--output=json"]);
    assert_eq!(code_5, 1i32, "{out}");
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "test_outcome").is_empty(),
        "the collected result itself stays complete and is counted: {out}"
    );
    assert_eq!(
        event(&events, "command_finished")["tests"],
        serde_json::json!({"passed": 1i32, "failed": 0i32, "cached": 0i32, "no_cases": 0i32, "skipped": 0i32})
    );
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(false)
    );
}

#[test]
fn a_summary_without_results_is_its_own_outcome_without_cases() {
    let harness = Harness {
        bazel_code: 1,
        raw_bep: Some(vec![summary_line("//a:broken", "FAILED_TO_BUILD")]),
        ..Harness::new("test-summary-only")
    };
    let (code, out, _) = harness.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let outcome = event(&events, "test_outcome");
    assert_eq!(outcome["target"], serde_json::json!("//a:broken"));
    assert_eq!(outcome["status"], serde_json::json!("failed_to_build"));
    assert_eq!(
        outcome["bazel_status"],
        serde_json::json!("FAILED_TO_BUILD")
    );
    assert_eq!(outcome["evidence_complete"], serde_json::json!(false));
    for field in ["cases_total", "run", "shard", "attempt", "cached"] {
        assert!(outcome.get(field).is_none(), "{field}: {out}");
    }

    let harness_16 = Harness {
        raw_bep: Some(vec![summary_line("//a:t", "PASSED")]),
        ..Harness::new("test-summary-only-pass")
    };
    let (code_4, _, err) = harness_16.run(&["test", "--output=text"]);
    assert_eq!(code_4, 1i32, "a summary is not a collected result: {err}");
    assert!(
        err.contains("no test result was reported for //a:t (summary PASSED)"),
        "{err}"
    );
}

#[test]
fn a_test_that_fails_to_build_is_its_own_outcome() {
    let configured = |label: &str| {
        serde_json::json!({
            "id": {"targetConfigured": {"label": label}},
            "configured": {"targetKind": "sh_test rule", "testSize": "MEDIUM"},
        })
        .to_string()
    };
    let completed = |label: &str, success: bool| {
        serde_json::json!({
            "id": {"targetCompleted": {"label": label, "configuration": {"id": "cfg1"}}},
            "completed": {"success": success},
        })
        .to_string()
    };
    let harness = Harness::new("test-unbuilt");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_15 = Harness {
        bazel_code: 1,
        raw_bep: Some(vec![
            configured("//a:broken"),
            configured("//a:t"),
            serde_json::json!({
                "id": {"targetCompleted": {"label": "//a:broken", "configuration": {"id": "cfg1"}}},
                "completed": {"outputGroup": [{"name": "default", "fileSets": []}]},
            })
            .to_string(),
            completed("//a:t", true),
            test_result_line("//a:t", &[(String::from("test.xml"), uri)]),
        ]),
        ..harness
    };
    let (code, out, _) = harness_15.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["target"], serde_json::json!("//a:broken"));
    assert_eq!(outcomes[0]["status"], serde_json::json!("failed_to_build"));
    assert_eq!(outcomes[0]["configuration"], serde_json::json!("cfg1"));
    assert_eq!(outcomes[0]["evidence_complete"], serde_json::json!(false));
    for field in [
        "bazel_status",
        "cases_total",
        "run",
        "shard",
        "attempt",
        "cached",
    ] {
        assert!(outcomes[0].get(field).is_none(), "{field}: {out}");
    }
    let failures = events_of_kind(&events, "build_failure");
    assert_eq!(failures.len(), 1, "{out}");
    assert_eq!(failures[0]["target"], serde_json::json!("//a:broken"));
    assert!(
        events_of_kind(&events, "error")
            .iter()
            .all(|error| error["code"] != "incomplete_results"),
        "{out}"
    );
    let finished = event(&events, "command_finished");
    assert_eq!(finished["results_complete"], serde_json::json!(false));

    let harness_14 = Harness {
        bazel_code: 1,
        raw_bep: Some(vec![
            configured("//a:broken"),
            completed("//a:broken", false),
            summary_line("//a:broken", "FAILED_TO_BUILD"),
        ]),
        ..Harness::new("test-unbuilt-summarized")
    };
    let (code_3, out_3, _) = harness_14.run(&["test", "--output=json"]);
    assert_eq!(code_3, 1i32, "{out_3}");
    let events_3 = json_events(&out_3);
    let outcomes_2 = events_of_kind(&events_3, "test_outcome");
    assert_eq!(outcomes_2.len(), 1, "{out_3}");
    assert_eq!(
        outcomes_2[0]["bazel_status"],
        serde_json::json!("FAILED_TO_BUILD")
    );
}

#[test]
fn skipped_targets_are_reported_without_blocking_collected_results() {
    let harness = Harness::new("test-skipped");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let configured = serde_json::json!({
        "id": {"targetConfigured": {"label": "//a:windows_only"}},
        "configured": {"targetKind": "sh_test rule", "testSize": "SMALL"},
    })
    .to_string();
    let skipped = serde_json::json!({
        "id": {"targetCompleted": {"label": "//a:windows_only", "configuration": {"id": "cfg1"}}},
        "aborted": {"reason": "SKIPPED"},
    })
    .to_string();
    let harness_13 = Harness {
        raw_bep: Some(vec![
            configured.clone(),
            skipped.clone(),
            test_result_line("//a:t", &[(String::from("test.xml"), uri)]),
        ]),
        ..harness
    };
    let (code, out, _) = harness_13.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["target"], serde_json::json!("//a:windows_only"));
    assert_eq!(outcomes[0]["status"], serde_json::json!("skipped"));
    assert_eq!(outcomes[0]["configuration"], serde_json::json!("cfg1"));
    assert!(outcomes[0].get("evidence_complete").is_none(), "{out}");
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(true)
    );

    let only_skipped = Harness {
        raw_bep: Some(vec![configured, skipped]),
        ..Harness::new("test-only-skipped")
    };
    let (code_2, out_2, _) = only_skipped.run(&["test", "--output=json"]);
    assert_eq!(code_2, 0i32, "nothing was selected to run: {out_2}");
    let events_2 = json_events(&out_2);
    assert_eq!(
        event(&events_2, "test_outcome")["status"],
        serde_json::json!("skipped")
    );
}

fn filtered_target_lines() -> Vec<String> {
    vec![
        serde_json::json!({
            "id": {"targetConfigured": {"label": "//a:slow"}},
            "configured": {"targetKind": "sh_test rule", "testSize": "LARGE"},
        })
        .to_string(),
        serde_json::json!({
            "id": {"targetCompleted": {"label": "//a:slow", "configuration": {"id": "cfg1"}}},
            "completed": {"success": true},
        })
        .to_string(),
    ]
}

#[test]
fn filtered_targets_are_reported_and_counted() {
    let harness = Harness::new("test-filtered");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let mut lines = filtered_target_lines();
    lines.push(test_result_line(
        "//a:t",
        &[(String::from("test.xml"), uri)],
    ));
    let harness_12 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, out, _) = harness_12.run(&["test", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert_eq!(outcomes.len(), 1, "{out}");
    assert_eq!(outcomes[0]["target"], serde_json::json!("//a:slow"));
    assert_eq!(outcomes[0]["status"], serde_json::json!("filtered"));
    assert!(outcomes[0].get("evidence_complete").is_none(), "{out}");
    let notices = events_of_kind(&events, "notice")
        .into_iter()
        .filter(|notice| notice["code"] == serde_json::json!("tests_filtered"))
        .count();
    assert_eq!(notices, 1, "{out}");
    let finished = event(&events, "command_finished");
    assert_eq!(
        finished["tests"]["skipped"],
        serde_json::json!(1i32),
        "{out}"
    );
    assert_eq!(
        finished["tests"]["failed"],
        serde_json::json!(0i32),
        "{out}"
    );
}

#[test]
fn skipped_targets_print_a_summary_line_and_keep_the_exit_code() {
    let harness = Harness::new("test-skipped-notice");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let lines = vec![
        serde_json::json!({
            "id": {"targetConfigured": {"label": "//a:skip"}},
            "configured": {"targetKind": "sh_test rule", "testSize": "SMALL"},
        })
        .to_string(),
        serde_json::json!({
            "id": {"targetCompleted": {"label": "//a:skip", "configuration": {"id": "cfg1"}}},
            "aborted": {"reason": "SKIPPED"},
        })
        .to_string(),
        test_result_line("//a:t", &[(String::from("test.xml"), uri)]),
    ];
    let harness_11 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_11.run(&["test", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        skipped_lines(&err),
        ["skipped 1 target incompatible with this platform; dx status --all lists what it lacks"],
        "{err}"
    );
}

fn skipped_lines(err: &str) -> Vec<&str> {
    dx_notes(err)
        .into_iter()
        .filter(|note| note.starts_with("skipped "))
        .collect()
}

fn skipped_line(label: &str, configuration: &str) -> String {
    serde_json::json!({
        "id": {"targetCompleted": {"label": label, "configuration": {"id": configuration}}},
        "aborted": {"reason": "SKIPPED"},
    })
    .to_string()
}

fn skipped_harness(name: &str, verb: &str, skips: &[(&str, &str)]) -> Harness {
    let harness = Harness::new(name);
    let mut lines = Vec::new();
    if verb == "test" {
        for (label, _) in skips {
            lines.push(
                serde_json::json!({
                    "id": {"targetConfigured": {"label": label}},
                    "configured": {"targetKind": "sh_test rule", "testSize": "SMALL"},
                })
                .to_string(),
            );
        }
        let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
        lines.push(test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        ));
    }
    lines.extend(skips.iter().map(|(label, cfg)| skipped_line(label, cfg)));
    Harness {
        raw_bep: Some(lines),
        ..harness
    }
}

fn skipped_notices(out: &str) -> Vec<serde_json::Value> {
    let events = json_events(out);
    events_of_kind(&events, "notice")
        .into_iter()
        .filter(|notice| notice["code"] == "targets_skipped")
        .cloned()
        .collect()
}

#[test]
fn json_lists_sorted_unique_skipped_labels_for_test_and_build() {
    for verb in ["test", "build"] {
        let skips = [("//b:z", "c1"), ("//a:x", "c1"), ("//b:z", "c2")];
        let harness = skipped_harness("skipped-labels", verb, &skips);
        let (code, out, _) = harness.run(&[verb, "--output=json"]);
        assert_eq!(code, 0i32, "{verb}: {out}");
        let notices: Vec<_> = skipped_notices(&out)
            .iter()
            .map(|notice| {
                (
                    notice["labels"].clone(),
                    notice["message"].clone(),
                    notice.get("language").cloned(),
                )
            })
            .collect();
        assert_eq!(
            notices,
            [(
                serde_json::json!(["//a:x", "//b:z"]),
                serde_json::json!(
                    "skipped 2 targets incompatible with this platform; dx status --all lists what it lacks"
                ),
                None
            )],
            "{verb}: {out}"
        );
    }
}

#[test]
fn text_prints_one_skipped_line_for_test_and_build() {
    for verb in ["test", "build"] {
        let harness = skipped_harness("skipped-text", verb, &[("//a:x", "c1"), ("//b:z", "c1")]);
        let (code, _, err) = harness.run(&[verb, "--output=text"]);
        assert_eq!(code, 0i32, "{verb}: {err}");
        assert_eq!(
            skipped_lines(&err),
            [
                "skipped 2 targets incompatible with this platform; dx status --all lists what it lacks"
            ],
            "{verb}: {err}"
        );
    }
}

#[test]
fn no_skips_print_no_notice_for_test_and_build() {
    for verb in ["test", "build"] {
        let harness = skipped_harness("skipped-none", verb, &[]);
        let (code, out, err) = harness.run(&[verb, "--output=json"]);
        assert_eq!(code, 0i32, "{verb}: {out}{err}");
        assert!(skipped_notices(&out).is_empty(), "{verb}: {out}");
        let (_, _, text) = harness.run(&[verb, "--output=text"]);
        assert_eq!(skipped_lines(&text), Vec::<&str>::new(), "{verb}: {text}");
    }
}

#[test]
fn filtered_targets_print_a_stderr_line_in_text_mode() {
    let harness = Harness::new("test-filtered-text");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let mut lines = filtered_target_lines();
    lines.push(test_result_line(
        "//a:t",
        &[(String::from("test.xml"), uri)],
    ));
    let harness_10 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_10.run(&["test", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        matches!(
            stderr_diagnostics(&err)[..],
            [("tests_filtered", message)] if message.contains("//a:slow")
        ),
        "{err}"
    );
}

#[test]
fn coverage_reports_filtered_targets() {
    let mut harness = Harness::coverage("cov-filtered", MINIMAL_LCOV.as_bytes());
    let mut lines = filtered_target_lines();
    lines.extend(harness.raw_bep.take().expect("bep"));
    harness.raw_bep = Some(lines);
    let (_, out, _) = harness.run(&["coverage", "--output=json"]);
    let events = json_events(&out);
    let outcomes = events_of_kind(&events, "test_outcome");
    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["status"] == serde_json::json!("filtered")),
        "{out}"
    );
}
