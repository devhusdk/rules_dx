use super::super::explain_selection_stop;
use super::runners::FailAt;
use super::runners::FailFrom;
use super::support::SHARED_BUILD_LAUNCHES;
use super::support::fail_shared_build_under;
use super::support::launched_phases;
use super::support::partial_failure_harness;
use super::support::refused_format;
use super::support::staged_runner;
use super::support::umbrella_invocation;
use crate::exec::test_support::FORMAT_ASPECT;
use crate::exec::test_support::FakeRunner;
use crate::exec::test_support::Harness;
use crate::exec::test_support::LINT_ASPECT;
use crate::exec::test_support::RENDERED_E0308;
use crate::exec::test_support::event_codes;
use crate::exec::test_support::events_of_kind;
use crate::exec::test_support::failed_action;
use crate::exec::test_support::failed_target;
use crate::exec::test_support::intended_witness;
use crate::exec::test_support::json_events;
use crate::exec::test_support::stderr_file;
use core::cell::Cell;
use dx_output::OutputMode;
use quality_result::proto::Convergence;
use serde_json::Value;
use std::fs;

const REFUSED_FORMAT_LAUNCHES: [&str; 5] = ["generate", "format", "lint", "typecheck", "generate"];

fn compile_fail_at_lint(harness: &Harness) -> FailAt<FakeRunner> {
    let uri = stderr_file(harness, "lint-clippy", RENDERED_E0308);
    FailAt {
        at: 2,
        bep_line: failed_action("//app:bin", "c1", "Clippy", "out/bin.clippy", &uri),
        code: 1,
        inner: harness.runner(),
        launches: Cell::new(0),
    }
}

#[test]
fn fix_apply_fails_when_format_refuses_a_stale_source() {
    let harness_10 = refused_format("umbrella-fix-refused-json");
    let (code_8, out_5, err_6) = harness_10.run(&["check", "--apply", "--output=json"]);
    assert_eq!(code_8, 1i32, "{out_5}{err_6}");
    assert_eq!(
        fs::read(harness_10.workspace.join("src/a.py")).expect("source"),
        b"z = 2\n"
    );
    let events = json_events(&out_5);
    let refusals: Vec<(&str, &str, &str)> = events_of_kind(&events, "change")
        .into_iter()
        .map(|change| {
            (
                change["correlation"].as_str().expect("correlation"),
                change["path"].as_str().expect("path"),
                change["reason"].as_str().expect("reason"),
            )
        })
        .collect();
    assert_eq!(
        refusals,
        ["check/format", "check/lint", "check/typecheck"].map(|phase| (
            phase,
            "src/a.py",
            "stale_source"
        )),
        "{out_5}"
    );
    let format_finished = events_of_kind(&events, "phase_finished")
        .into_iter()
        .find(|event| event["phase"] == "format")
        .expect("format finished");
    assert_eq!(format_finished["exit_code"], 1i32, "{out_5}");
    assert_eq!(
        format_finished["changes"]["refused"],
        serde_json::json!(1i32),
        "{out_5}"
    );
    assert!(
        events.iter().all(|event| !event["correlation"]
            .as_str()
            .is_some_and(|correlation| correlation.starts_with("verify/"))),
        "{out_5}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(1i32)
    );
    assert_eq!(
        launched_phases(&harness_10),
        REFUSED_FORMAT_LAUNCHES,
        "generate is re-checked after the apply; the refused format is not"
    );
}

#[test]
fn fix_runs_every_phase_after_a_tool_failure() {
    let harness = Harness::umbrella_clean("umbrella-fix-tool-failure");
    let runner = fail_shared_build_under(&harness, FORMAT_ASPECT, 1);
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and the build every quality phase reads"
    );
    let events = json_events(&out);
    let started: Vec<&str> = events_of_kind(&events, "phase_started")
        .iter()
        .map(|event| event["phase"].as_str().expect("phase"))
        .collect();
    assert_eq!(started, vec!["generate", "format", "lint", "typecheck"]);
    let failures: Vec<&str> = events_of_kind(&events, "error")
        .iter()
        .map(|event| event["correlation"].as_str().expect("correlation"))
        .collect();
    assert_eq!(failures, vec!["check/format"], "{out}");
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .all(|notice| notice["code"] != "umbrella_phase_skipped"),
        "{out}"
    );
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
}

fn fix_apply_lint_fails(
    harness: &Harness,
    verify_result: &[u8],
    output: &str,
) -> (i32, String, String) {
    let mut staged = staged_runner(
        harness,
        harness
            .staged_artifacts()
            .iter()
            .map(|entry| {
                let path = &entry.0;
                (path.clone(), verify_result.to_vec())
            })
            .collect(),
        Some(intended_witness("check", true, "", "")),
        5,
    );
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    staged.clean_files = staged
        .apply_files
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    staged.clean_from = 1;
    let runner = FailFrom {
        code: 7,
        from: 2,
        inner: staged,
        launches: Cell::new(0),
        to: Some(3),
    };
    let output_flag = format!("--output={output}");
    let inv = umbrella_invocation(harness, &["check", "--apply", output_flag.as_str()]);
    harness.execute_with(&inv, &runner)
}

#[test]
fn fix_apply_partial_failure_rechecks_passing_phases() {
    let harness = partial_failure_harness("umbrella-fix-partial-recheck");
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let (code, out, err) = fix_apply_lint_fails(&harness, &clean, "json");
    let events = json_events(&out);
    let lint_code = events
        .iter()
        .find(|event| event["event"] == "phase_finished" && event["phase"] == "lint")
        .expect("lint finished")["exit_code"]
        .as_i64()
        .expect("lint code");
    assert_ne!(lint_code, 0, "{out}");
    assert_eq!(i64::from(code), lint_code, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before lint failed"
    );
    let verify: Vec<&str> = events
        .iter()
        .filter_map(|event| event["correlation"].as_str())
        .filter(|correlation| correlation.starts_with("check/verify/"))
        .collect();
    assert!(verify.contains(&"check/verify/format"), "{out}{err}");
    assert!(!verify.contains(&"check/verify/lint"), "{out}");
    assert!(
        err.contains("verification passed after apply for generate, format")
            && err.contains("failed during apply: lint"),
        "{err}"
    );
    assert_eq!(
        events_of_kind(&events, "command_finished").len(),
        1,
        "{out}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(lint_code)
    );
}

#[test]
fn fix_apply_partial_failure_reports_a_failing_recheck() {
    let harness = partial_failure_harness("umbrella-fix-partial-recheck-fails");
    let unstable =
        quality_result::decode_validated(&Harness::result_full(vec![], vec![], vec![], vec![]))
            .map(|mut result| {
                result.convergence = Convergence::Oscillation as i32;
                result.completed_rounds = 2;
                quality_result::encode_validated(&result).expect("encode")
            })
            .expect("valid result");
    let (code, out, err) = fix_apply_lint_fails(&harness, &unstable, "text");
    assert_eq!(code, 7i32, "the failed phase's code stays: {out}{err}");
    assert!(
        err.contains("dx: verification_failed: format failed verification after apply"),
        "{err}"
    );
}

#[test]
fn fix_apply_does_not_recheck_the_failed_phase() {
    let mut harness = Harness::new("umbrella-fix-failed-no-verify");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = staged_runner(
        &harness,
        harness.staged_artifacts(),
        Some(intended_witness("check", true, "", "")),
        5,
    );
    let runner = FailFrom {
        code: 1,
        from: 3,
        inner: staged,
        launches: Cell::new(0),
        to: Some(4),
    };
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before typecheck failed"
    );
    assert_eq!(
        launched_phases(&harness),
        [
            "generate",
            "format",
            "lint",
            "typecheck",
            "generate",
            "generate",
            "format"
        ],
        "the generate and format rechecks follow the apply, never the failed typecheck"
    );
    let events = json_events(&out);
    assert!(
        events.iter().all(|event| event["correlation"]
            .as_str()
            .is_none_or(|correlation| correlation != "verify/typecheck")),
        "{out}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(1i32)
    );
}

#[test]
fn check_runs_every_phase_after_a_tool_failure() {
    let harness = Harness::umbrella_clean("umbrella-check-tool-failure");
    let runner = fail_shared_build_under(&harness, LINT_ASPECT, 1);
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=text"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        out.contains("Running typecheck analysis for //test:corpus"),
        "{out}"
    );
    assert!(out.contains("Running generate for //test:corpus"), "{out}");
    assert!(
        err.contains("dx: analysis_failed: lint analysis failed"),
        "{err}"
    );
    assert!(
        err.contains("dx: phases: generate clean, format clean, lint failed, typecheck clean"),
        "{err}"
    );
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and the build every quality phase reads"
    );
}

#[test]
fn check_runs_every_phase_after_a_lint_compile_error() {
    let harness = Harness::umbrella_clean("umbrella-check-compile");
    let mut runner = compile_fail_at_lint(&harness);
    runner.at = 1;
    runner.bep_line = format!(
        "{}\n{}",
        runner.bep_line,
        failed_target("//app:bin", LINT_ASPECT)
    );
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and the build every quality phase reads"
    );
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .all(|notice| notice["code"] != "umbrella_phase_skipped"),
        "{out}"
    );
    let errors = events_of_kind(&events, "error");
    assert!(
        errors.iter().any(|event| event["code"] == "bazel_failed"
            && event["cause"] == "bazel"
            && event["correlation"] == "check/lint"),
        "{out}"
    );
    assert!(!event_codes(&events).contains(&"analysis_failed"), "{out}");
    let failures = events_of_kind(&events, "build_failure");
    assert_eq!(failures.len(), 1, "{out}");
    assert_eq!(failures[0]["correlation"], "check/lint");
    assert_eq!(
        failures[0]["diagnostics"]["items"][0]["path"],
        "app/src/main.rs"
    );
    assert_eq!(events.last().expect("last")["exit_code"], 1i32, "{out}");
}

#[test]
fn fix_stops_after_a_lint_compile_error() {
    let harness = Harness::umbrella_clean("umbrella-fix-compile");
    let runner = compile_fail_at_lint(&harness);
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        launched_phases(&harness),
        ["generate", "format", "lint"],
        "typecheck never launches"
    );
    let events = json_events(&out);
    let skipped: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
        .filter_map(|notice| notice["message"].as_str())
        .collect();
    assert_eq!(
        skipped,
        vec!["typecheck skipped after lint failed to compile"]
    );
    let errors = events_of_kind(&events, "error");
    assert!(
        errors
            .iter()
            .any(|event| event["code"] == "bazel_failed" && event["correlation"] == "check/lint"),
        "{out}"
    );
}

#[test]
fn a_selection_stop_without_an_error_event_gains_one_before_the_closing_event() {
    let started = br#"{"event":"phase_started","phase":"format"}"#;
    let finished = br#"{"event":"phase_finished","phase":"format","exit_code":2}"#;
    let mut out = [&started[..], b"\n", &finished[..], b"\n"].concat();
    let mut err = b"ERROR: no such target\nINFO: done\n".to_vec();
    explain_selection_stop(OutputMode::Json, "format", 2, (&mut out, &mut err));
    let lines: Vec<Value> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("event"))
        .collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[1]["event"], "error");
    assert_eq!(lines[1]["code"], "invalid_scope");
    assert_eq!(lines[2]["event"], "phase_finished");
    let message = lines[1]["message"].as_str().expect("message");
    assert!(message.contains("INFO: done"), "{message}");
    assert!(
        message.contains("pass a Bazel label or package"),
        "{message}"
    );
}

#[test]
fn a_selection_stop_that_already_has_an_error_event_is_left_alone() {
    let error = br#"{"event":"error","code":"invalid_arguments","message":"x"}"#;
    let mut out = [&error[..], b"\n"].concat();
    let before = out.clone();
    let mut err = Vec::new();
    explain_selection_stop(OutputMode::Json, "format", 2, (&mut out, &mut err));
    assert_eq!(out, before);
}

#[test]
fn a_silent_text_selection_stop_writes_a_stderr_line() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    explain_selection_stop(
        OutputMode::Text { quiet: false },
        "format",
        2,
        (&mut out, &mut err),
    );
    let text = String::from_utf8(err).expect("utf8");
    assert!(
        text.starts_with("dx: invalid_scope: format rejected"),
        "{text}"
    );
}

#[test]
fn umbrella_stdout_report_is_rejected_pre_exec() {
    let harness = Harness::umbrella_clean("umbrella-stdout-report");
    let (code, _, err) = harness.run(&["check", "--report=sarif=-", "--output=text"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("share one stdout document"), "{err}");
    assert!(harness.seen_env.borrow().is_empty(), "no phase launched");
}
