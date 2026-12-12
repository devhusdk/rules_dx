use super::failures::cut;
use super::{
    EVENT_MESSAGE_LIMIT, FAILING_CASE_LIMIT, FinishedCounts, TestCase, TestCounts, TestOutcome,
    command_finished, command_started, nest_phase_event, read_event, report_event, schema,
    test_outcome_event, test_result_record, write_event,
};
use crate::validation::OutputError;
use serde_json::Value;
use std::io::Error;
use std::io::ErrorKind;
use std::io::Result;
use std::io::Write;

#[test]
fn a_case_with_line_zero_leaves_the_line_out() {
    let outcome = TestOutcome {
        cases: vec![TestCase {
            line: Some(0),
            name: "t".to_owned(),
            outcome: "failed".to_owned(),
            ..TestCase::default()
        }],
        evidence_complete: true,
        outcome: "failed".to_owned(),
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    };
    let event = test_outcome_event(&outcome).expect("event");
    assert_eq!(event["failing_cases"][0].get("line"), None);
    let record = test_result_record(&outcome).expect("record");
    assert_eq!(record["cases"][0].get("line"), None);
}

#[test]
fn readers_reject_other_schema_majors() {
    let line =
        serde_json::to_string(&command_started("lint", "check").expect("started")).expect("line");
    assert_eq!(
        read_event(&line).expect("current")["event"],
        "command_started"
    );
    let newer = r#"{"schema":{"major":4,"minor":6},"event":"future","added":1}"#;
    assert_eq!(read_event(newer).expect("newer minor")["added"], 1u64);
    assert_eq!(
        read_event(r#"{"schema":{"major":1,"minor":1},"event":"command_started"}"#)
            .expect_err("old major"),
        OutputError::UnsupportedSchema { major: 1, minor: 1 }
    );
    assert_eq!(
        read_event(r#"{"schema":{"major":2,"minor":0},"event":"x"}"#).expect_err("old major"),
        OutputError::UnsupportedSchema { major: 2, minor: 0 }
    );
    assert_eq!(
        read_event(r#"{"schema":{"major":5,"minor":0},"event":"x"}"#).expect_err("new major"),
        OutputError::UnsupportedSchema { major: 5, minor: 0 }
    );
    for bad in [
        "",
        "Running lint",
        "[]",
        r#"{"event":"x"}"#,
        r#"{"schema":{"major":3},"event":"x"}"#,
        r#"{"schema":{"major":3,"minor":0}}"#,
    ] {
        assert_eq!(read_event(bad).expect_err(bad), OutputError::NotAnEvent);
    }
}

#[test]
fn nested_phases_never_finish_the_parent() {
    let started = command_started("format", "check").expect("started");
    let started_nested =
        nest_phase_event(started, "check", "format", "check/format").expect("nest");
    assert_eq!(started_nested["event"], "phase_started");
    assert_eq!(started_nested["command"], "check");
    assert_eq!(started_nested["phase"], "format");
    assert_eq!(started_nested["mode"], "check");
    assert_eq!(started_nested["correlation"], "check/format");
    let finished = command_finished(
        1,
        &FinishedCounts {
            results_complete: Some(true),
            ..FinishedCounts::default()
        },
    );
    let finished_nested =
        nest_phase_event(finished, "check", "format", "check/format").expect("nest");
    assert_eq!(finished_nested["event"], "phase_finished");
    assert_eq!(finished_nested["exit_code"], 1i32);
    assert_eq!(finished_nested["results_complete"], true);
    let report = report_event("sarif", "out.sarif", true).expect("report");
    let report_nested = nest_phase_event(report, "check", "lint", "check/lint").expect("nest");
    assert_eq!(report_nested["event"], "report");
    assert_eq!(report_nested.get("phase"), None);
    assert_eq!(report_nested["correlation"], "check/lint");
    let twice = nest_phase_event(
        nest_phase_event(
            command_started("lint", "check").expect("started"),
            "check",
            "lint",
            "check/lint",
        )
        .expect("nest"),
        "check",
        "lint",
        "check/lint",
    );
    assert_eq!(twice.expect_err("nested twice"), OutputError::NotAnEvent);
    let _error24 = nest_phase_event(Value::Null, "check", "lint", "check/lint")
        .expect_err("expected an error");
    let _error25 =
        nest_phase_event(schema(), "check", "lint", "check/lint").expect_err("expected an error");
    let _error39 = nest_phase_event(
        command_finished(0, &FinishedCounts::default()),
        "",
        "lint",
        "c",
    )
    .unwrap_err();
}

#[test]
fn outcome_shape_omits_defaults() {
    let event = test_outcome_event(&TestOutcome {
        artifacts_collected: 1,
        attempt: Some(2),
        cached: Some(false),
        cases: vec![
            TestCase {
                name: "ok".to_owned(),
                outcome: "passed".to_owned(),
                ..TestCase::default()
            },
            TestCase {
                classname: Some("suite".to_owned()),
                message: Some("boom".to_owned()),
                name: "fails".to_owned(),
                outcome: "failed".to_owned(),
                ..TestCase::default()
            },
        ],
        cases_error: Some(0),
        cases_failed: Some(1),
        cases_skipped: Some(0),
        cases_total: Some(3),
        duration_millis: Some(29),
        evidence_complete: true,
        log_path: Some("/out/test.log".to_owned()),
        log_tail: Some("last\n".to_owned()),
        outcome: "failed".to_owned(),
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    })
    .expect("outcome");
    assert_eq!(event["event"], "test_outcome");
    assert_eq!(event["outcome"], "failed");
    assert_eq!(event["attempt"], 2u64);
    assert_eq!(event["cases_failed"], 1u64);
    assert_eq!(event["failing_cases"].as_array().expect("cases").len(), 1);
    assert_eq!(event["failing_cases"][0]["name"], "fails");
    assert_eq!(event["failing_cases"][0]["classname"], "suite");
    assert_eq!(event["failing_cases"][0]["message"], "boom");
    assert_eq!(event["log_path"], "/out/test.log");
    assert_eq!(event["log_tail"], "last\n");
    for field in [
        "configuration",
        "status",
        "cases_error",
        "cases_skipped",
        "artifacts",
        "evidence_complete",
        "cases_omitted",
        "cases",
        "final",
    ] {
        assert_eq!(event.get(field), None, "{field} is left out");
    }
    let replaced = TestOutcome {
        attempt: Some(1),
        evidence_complete: true,
        outcome: "failed".to_owned(),
        superseded: true,
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    };
    assert_eq!(
        test_outcome_event(&replaced).expect("event")["final"],
        false
    );
    assert_eq!(
        test_result_record(&replaced).expect("record")["final"],
        false
    );
    let incomplete = test_outcome_event(&TestOutcome {
        artifacts_missing: 1,
        cases_omitted: 3,
        outcome: "unknown".to_owned(),
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    })
    .expect("incomplete");
    assert_eq!(
        incomplete["artifacts"],
        serde_json::json!({"missing": 1u64})
    );
    assert_eq!(incomplete["evidence_complete"], false);
    assert_eq!(incomplete["cases_omitted"], 3u64);
    let _error26 = test_outcome_event(&TestOutcome::default()).expect_err("expected an error");
    let _error38 = test_outcome_event(&TestOutcome {
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    })
    .unwrap_err();
}

#[test]
fn failing_cases_are_bounded_in_the_event_but_complete_in_the_record() {
    let cases: Vec<TestCase> = (0u32..12u32)
        .map(|n| TestCase {
            message: Some("x".repeat(EVENT_MESSAGE_LIMIT + 10)),
            name: format!("case{n}"),
            outcome: "failed".to_owned(),
            ..TestCase::default()
        })
        .collect();
    let outcome = TestOutcome {
        cases,
        evidence_complete: true,
        outcome: "failed".to_owned(),
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    };
    let event = test_outcome_event(&outcome).expect("event");
    assert_eq!(
        event["failing_cases"].as_array().expect("cases").len(),
        FAILING_CASE_LIMIT
    );
    assert_eq!(event["failing_cases_omitted"], 2u64);
    assert_eq!(
        event["failing_cases"][0]["message"]
            .as_str()
            .expect("message")
            .len(),
        EVENT_MESSAGE_LIMIT
    );
    let record = test_result_record(&outcome).expect("record");
    assert_eq!(record.get("event"), None);
    assert_eq!(record.get("schema"), None);
    assert_eq!(record["cases"].as_array().expect("cases").len(), 12);
    assert_eq!(
        record["cases"][0]["message"].as_str().expect("m").len(),
        EVENT_MESSAGE_LIMIT + 10
    );
}

#[test]
fn cut_stops_on_a_char_boundary() {
    for wide in ["\u{e9}", "\u{20ac}", "\u{1f30d}"] {
        let message = format!("{}{wide}tail", "x".repeat(EVENT_MESSAGE_LIMIT - 1));
        let out = cut(&message, EVENT_MESSAGE_LIMIT);
        assert_eq!(out, "x".repeat(EVENT_MESSAGE_LIMIT - 1), "{wide}");
        assert!(out.len() <= EVENT_MESSAGE_LIMIT);
    }
    let exact = format!("{}\u{e9}tail", "x".repeat(EVENT_MESSAGE_LIMIT - 2));
    let out = cut(&exact, EVENT_MESSAGE_LIMIT);
    assert_eq!(out.len(), EVENT_MESSAGE_LIMIT);
    assert!(out.ends_with('\u{e9}'));
    assert_eq!(cut("", 5), "");
    assert_eq!(cut("abc", 0), "");
    assert_eq!(cut("\u{e9}", 1), "");
}

#[test]
fn a_multibyte_case_message_straddling_the_limit_is_cut_whole() {
    let message = format!("{}\u{1f30d}tail", "x".repeat(EVENT_MESSAGE_LIMIT - 2));
    let outcome = TestOutcome {
        cases: vec![TestCase {
            message: Some(message.clone()),
            name: "wide".to_owned(),
            outcome: "failed".to_owned(),
            ..TestCase::default()
        }],
        evidence_complete: true,
        outcome: "failed".to_owned(),
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    };
    let event = test_outcome_event(&outcome).expect("event");
    let json = serde_json::to_string(&event).expect("json");
    let parsed: Value = serde_json::from_str(&json).expect("valid json");
    let cut_message = parsed["failing_cases"][0]["message"]
        .as_str()
        .expect("message");
    assert!(cut_message.len() <= EVENT_MESSAGE_LIMIT);
    assert!(message.starts_with(cut_message));
    assert!(!cut_message.contains('\u{1f30d}'));
    assert!(!cut_message.contains('\u{fffd}'));
    assert_eq!(cut_message, "x".repeat(EVENT_MESSAGE_LIMIT - 2));
    let record = test_result_record(&outcome).expect("record");
    assert_eq!(
        record["cases"][0]["message"].as_str(),
        Some(message.as_str())
    );
}

#[test]
fn finished_counts_report_passed_and_cached_tests() {
    let counts = |tests| {
        command_finished(
            0,
            &FinishedCounts {
                tests,
                ..FinishedCounts::default()
            },
        )
    };
    assert_eq!(
        counts(Some(TestCounts {
            cached: 2,
            failed: 1,
            no_cases: 3,
            passed: 5,
            skipped: 4,
        }))["tests"],
        serde_json::json!({"passed": 5u64, "failed": 1u64, "cached": 2u64, "no_cases": 3u64, "skipped": 4u64})
    );
    assert_eq!(
        counts(Some(TestCounts::default()))["tests"],
        serde_json::json!({"passed": 0u64, "failed": 0u64, "cached": 0u64, "no_cases": 0u64, "skipped": 0u64})
    );
    assert_eq!(counts(None).get("tests"), None);
}

#[test]
fn write_event_reports_broken_pipe() {
    struct BrokenPipe;
    impl Write for BrokenPipe {
        fn flush(&mut self) -> Result<()> {
            Ok(())
        }
        fn write(&mut self, _buf: &[u8]) -> Result<usize> {
            Err(Error::new(ErrorKind::BrokenPipe, "broken pipe"))
        }
    }
    let event = command_started("status", "default").expect("started");
    Write::flush(&mut BrokenPipe).expect("flush");
    let error = write_event(&mut BrokenPipe, &event).expect_err("broken pipe");
    assert!(error.is_broken_pipe());
}
