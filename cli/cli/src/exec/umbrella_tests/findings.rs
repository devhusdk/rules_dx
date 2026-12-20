use super::support::SHARED_BUILD_LAUNCHES;
use super::support::launched_phases;
use super::support::umbrella_invocation;
use crate::exec::test_support::AspectRunner;
use crate::exec::test_support::FORMAT_ASPECT;
use crate::exec::test_support::Harness;
use crate::exec::test_support::LINT_ASPECT;
use crate::exec::test_support::TYPECHECK_ASPECT;
use crate::exec::test_support::aspect_events;
use crate::exec::test_support::events_of_kind;
use crate::exec::test_support::intended_modify;
use crate::exec::test_support::intended_witness;
use crate::exec::test_support::json_events;
use core::cell::RefCell;
use std::fs;

#[test]
fn check_later_clean_phases_never_clear_earlier_findings() {
    let harness = Harness::umbrella_clean("umbrella-later-clean");
    let mut events = aspect_events(&harness, FORMAT_ASPECT, "format finding", true);
    events.extend(aspect_events(&harness, LINT_ASPECT, "", true));
    events.extend(aspect_events(&harness, TYPECHECK_ASPECT, "", true));
    let runner = AspectRunner {
        builds: RefCell::new(Vec::new()),
        events,
        inner: harness.runner(),
    };
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    let events_2 = json_events(&out);
    let findings: Vec<&str> = events_of_kind(&events_2, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_findings")
        .map(|notice| notice["correlation"].as_str().expect("correlation"))
        .collect();
    assert_eq!(findings, vec!["check/format"]);
    let finished = *events_of_kind(&events_2, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(true));
}

#[test]
fn check_below_threshold_findings_keep_every_phase_clean() {
    let mut harness = Harness::umbrella_clean("umbrella-below-threshold");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![Harness::diagnostic("unused", true)], vec![]),
    ));
    let (code, out, err) =
        harness.run(&["check", "//test:corpus", "--output=text", "--fail-on=error"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("dx: phases"), "{err}");
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and the shared build"
    );
}

#[test]
fn check_stops_on_a_rejected_scope_before_any_later_phase() {
    let harness = Harness::umbrella_findings("umbrella-bad-scope");
    let (code, out, err) = harness.run(&["check", "--output=text", "no/such/dir"]);
    assert_eq!(code, 2i32, "{out}{err}");
    assert!(
        err.contains("dx: phases: generate failed, format skipped"),
        "{err}"
    );
    assert!(harness.seen_env.borrow().is_empty(), "{out}{err}");
}

#[test]
fn check_reports_a_generate_exit_without_changes_as_a_tool_failure() {
    let mut harness = Harness::umbrella_clean("umbrella-generate-tool-failure");
    harness.generate_code = Some(1i32);
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("generate failed") && !err.contains("generate findings"),
        "{out}{err}"
    );
}

#[test]
fn check_reports_a_generate_exit_with_changes_but_no_patch_as_a_tool_failure() {
    let mut harness = Harness::umbrella_clean("umbrella-generate-no-patch");
    harness.generate_code = Some(1i32);
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("src/BUILD.bazel", b"old\n", b"new\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("generate failed") && !err.contains("generate findings"),
        "{out}{err}"
    );
}

#[test]
fn check_reports_generate_drift_first_and_runs_every_phase() {
    let mut harness = Harness::umbrella_clean("umbrella-generate-drift");
    harness.generate_code = Some(1i32);
    harness.patch = Some(b"--- a\n+++ b\n".to_vec());
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("src/BUILD.bazel", b"old\n", b"new\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let finished: Vec<(String, i64)> = events_of_kind(&events, "phase_finished")
        .iter()
        .map(|event| {
            (
                event["phase"].as_str().expect("phase").to_owned(),
                event["exit_code"].as_i64().expect("exit"),
            )
        })
        .collect();
    assert_eq!(
        finished,
        [
            ("generate".to_owned(), 1),
            ("format".to_owned(), 0),
            ("lint".to_owned(), 0),
            ("typecheck".to_owned(), 0)
        ]
    );
    let changes = events_of_kind(&events, "change");
    assert_eq!(changes.len(), 1, "{out}");
    assert_eq!(changes[0]["path"], "src/BUILD.bazel");
    assert_eq!(changes[0]["effect"], "proposed");
    assert!(events_of_kind(&events, "mutation").is_empty(), "{out}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert!(!harness.workspace.join("src/BUILD.bazel").exists());
    let last = events.last().expect("last");
    assert_eq!(last["exit_code"], 1i32, "{out}");
    assert_eq!(last["results_complete"], true, "{out}");
}
