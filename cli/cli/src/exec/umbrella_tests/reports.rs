use super::super::PhaseCollector;
use super::super::UMBRELLA_PHASES;
use super::runners::FailFrom;
use super::support::SHARED_BUILD_LAUNCHES;
use super::support::launched_phases;
use super::support::umbrella_invocation;
use crate::exec::test_support::Harness;
use crate::exec::test_support::event;
use crate::exec::test_support::event_codes;
use crate::exec::test_support::events_of_kind;
use crate::exec::test_support::json_events;
use alloc::collections::BTreeMap;
use core::cell::Cell;
use dx_exec_core::common::PhaseKind;
use dx_plan::reports;
use serde_json::Value;
use std::fs;
use std::io;
use std::io::Write;

#[test]
fn umbrella_unknown_report_is_rejected_pre_exec() {
    let harness = Harness::umbrella_clean("umbrella-unknown-report");
    let (code, _, err) = harness.run(&["check", "--report=junit=out.xml"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("unsupported report format"), "{err}");
    assert!(harness.seen_env.borrow().is_empty(), "no phase launched");
}

#[test]
fn umbrella_sarif_merges_executed_phases_in_order() {
    let harness = Harness::umbrella_clean("umbrella-sarif");
    let (code, out, err) = harness.run(&[
        "check",
        "//test:corpus",
        "--output=json",
        "--report=sarif=out.sarif",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let report = *events_of_kind(&events, "report")
        .last()
        .expect("umbrella report");
    assert_eq!(report["format"], serde_json::json!("sarif"));
    assert_eq!(report["path"], serde_json::json!("out.sarif"));
    assert_eq!(
        report["results_complete"],
        serde_json::json!(true),
        "every phase ran and every capture parsed"
    );
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(true)
    );
    let document: Value =
        serde_json::from_slice(&fs::read(harness.workspace.join("out.sarif")).expect("sarif"))
            .expect("SARIF JSON");
    assert_eq!(
        document["runs"].as_array().expect("runs").len(),
        2,
        "lint and typecheck each contribute one run"
    );
    assert_eq!(
        document["runs"][0], document["runs"][1],
        "both phases replay the shared clean fixture"
    );

    let (code_7, out_4, _) = harness.run(&[
        "check",
        "//test:corpus",
        "--output=text",
        "--report=sarif=out.sarif",
    ]);
    assert_eq!(code_7, 0i32, "{out_4}");
    assert_eq!(
        out_4.lines().last().expect("last line"),
        "Wrote sarif report to out.sarif."
    );
}

#[test]
fn fix_sarif_covers_only_executed_phases() {
    let mut harness = Harness::umbrella_findings("umbrella-sarif-stop");
    harness.free_disk_bytes = Some(1 << 20i32);
    let run = |output: &str| {
        let runner = FailFrom {
            code: 36,
            from: 1,
            inner: harness.runner(),
            launches: Cell::new(0),
            to: None,
        };
        let inv = umbrella_invocation(
            &harness,
            &["check", "//test:corpus", output, "--report=sarif=out.sarif"],
        );
        harness.execute_with(&inv, &runner)
    };
    let (code, out, err) = run("--output=json");
    assert_eq!(code, 36i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(
        events_of_kind(&events, "report")
            .last()
            .expect("umbrella report")["results_complete"],
        serde_json::json!(false),
        "a run stopped at the shared build leaves the report incomplete"
    );
    let document: Value =
        serde_json::from_slice(&fs::read(harness.workspace.join("out.sarif")).expect("sarif"))
            .expect("SARIF JSON");
    assert_eq!(
        document["runs"].as_array().expect("runs").len(),
        0,
        "no SARIF-capable phase finished, no runs"
    );

    let (code_6, _, err_5) = run("--diff");
    assert_eq!(code_6, 36i32);
    assert!(
        err_5.contains(
            "Wrote sarif report to out.sarif (incomplete: generate failed, \
             format failed, lint skipped, typecheck skipped)."
        ),
        "{err_5}"
    );
    assert!(
        err_5.contains(
            "dx: phases: generate failed, format failed, lint skipped, typecheck skipped"
        ),
        "{err_5}"
    );
}

#[test]
fn umbrella_sarif_skips_phase_that_could_not_render() {
    let harness = Harness::umbrella_findings("umbrella-sarif-unrendered");
    let (code, out, err) = harness.run(&[
        "check",
        "--apply",
        "--output=text",
        "--report=sarif=out.sarif",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("failed to render SARIF report"), "{err}");
    assert!(
        out.contains(
            "Wrote sarif report to out.sarif \
             (incomplete: generate failed, lint failed, typecheck failed)."
        ),
        "{out}"
    );
    let document: Value =
        serde_json::from_slice(&fs::read(harness.workspace.join("out.sarif")).expect("sarif"))
            .expect("SARIF JSON");
    assert!(
        document["runs"].as_array().expect("runs").is_empty(),
        "the phase that never rendered contributes no runs"
    );
}

#[test]
fn umbrella_report_write_failure_fails() {
    let harness = Harness::umbrella_clean("umbrella-report-fail");
    let (code, _, err) = harness.run(&[
        "check",
        "//test:corpus",
        "--output=text",
        "--report=sarif=missing-dir/out.sarif",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("report_failed"), "{err}");

    let (code_5, out, _) = harness.run(&[
        "check",
        "//test:corpus",
        "--output=json",
        "--report=sarif=missing-dir/out.sarif",
    ]);
    assert_eq!(code_5, 1i32, "{out}");
    assert!(
        event_codes(&json_events(&out)).contains(&"report_failed"),
        "{out}"
    );
}

#[test]
fn umbrella_report_into_a_directory_ends_with_one_finished() {
    let harness = Harness::umbrella_clean("umbrella-report-dir");
    fs::create_dir_all(harness.workspace.join("out.sarif")).expect("directory");
    let (code, out, _) = harness.run(&[
        "check",
        "//test:corpus",
        "--output=json",
        "--report=sarif=out.sarif",
    ]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let finished = events
        .iter()
        .filter(|event| event["event"] == "command_finished")
        .count();
    assert_eq!(finished, 1, "{out}");
    assert_eq!(
        events.last().expect("last")["event"],
        "command_finished",
        "{out}"
    );
    assert!(
        events.iter().any(|event| event["code"] == "report_failed"),
        "{out}"
    );
}

#[test]
fn umbrella_failed_phase_and_failed_report_still_fails() {
    let harness = Harness::umbrella_findings("umbrella-report-fail-stop");
    let (code, _, err) = harness.run(&[
        "check",
        "//test:corpus",
        "--output=text",
        "--report=sarif=missing-dir/out.sarif",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("report_failed"), "{err}");
}

#[test]
fn fix_json_reports_umbrella_lifecycle() {
    let harness = Harness::umbrella_clean("umbrella-fix-json");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(
        events.first().expect("first")["mode"],
        "check",
        "bare fix checks without --apply"
    );
    assert_eq!(events.last().expect("last")["exit_code"], 0i32);
}

#[test]
fn umbrella_diff_renders_every_phase_patch() {
    let harness = Harness::umbrella_findings("umbrella-diff");
    let (code, out, _) = harness.run(&["check", "//test:corpus", "--diff"]);
    assert_eq!(code, 1i32, "{out}");
    assert!(out.contains("src/a.py"), "{out}");
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and the shared build"
    );
}

#[test]
fn check_json_correlates_one_phase_start_per_phase() {
    let harness = Harness::umbrella_clean("umbrella-phase-events");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "operation").is_empty(),
        "{:?}",
        events_of_kind(&events, "operation")
    );
    let started = events_of_kind(&events, "phase_started");
    let described: Vec<(&str, &str, &str)> = started
        .iter()
        .map(|event| {
            (
                event["command"].as_str().expect("command"),
                event["phase"].as_str().expect("phase"),
                event["mode"].as_str().expect("mode"),
            )
        })
        .collect();
    assert_eq!(
        described,
        vec![
            ("check", "generate", "check"),
            ("check", "format", "check"),
            ("check", "lint", "check"),
            ("check", "typecheck", "check")
        ]
    );
    for (index, phase) in ["generate", "format", "lint", "typecheck"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            started[index]["correlation"],
            serde_json::json!(format!("check/{phase}")),
            "{phase}"
        );
    }
    assert!(
        events_of_kind(&events, "notice").is_empty(),
        "nothing skipped, nothing to notice"
    );
}

#[test]
fn check_skips_the_later_phases_after_bazel_runs_out_of_memory() {
    let harness = Harness::umbrella_clean("umbrella-out-of-memory");
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let runner = FailFrom {
        inner: harness.runner(),
        from: 1,
        to: None,
        code: 33,
        launches: Cell::new(0),
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 33i32, "{out}{err}");
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors[0]["code"], serde_json::json!("server_out_of_memory"));
    assert_eq!(errors[0]["cause"], serde_json::json!("host"));
    let skipped = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == serde_json::json!("umbrella_phase_skipped"))
        .count();
    assert!(skipped > 0, "{out}");
}

#[test]
fn umbrella_stdout_write_failure_is_operational() {
    struct FailAfterOne {
        seen: usize,
    }
    impl Write for FailAfterOne {
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.seen += 1;
            if self.seen == 1 {
                return Ok(buf.len());
            }
            Err(io::Error::other("boom"))
        }
    }

    let harness = Harness::umbrella_clean("umbrella-stdout-failure");
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let runner = harness.runner();
    let mut out = FailAfterOne { seen: 0 };
    let mut err = Vec::new();
    assert_eq!(
        harness.run_streams(&inv, &runner, &mut out, &mut err),
        1i32,
        "the first event lands, the phase events do not"
    );
    assert_eq!(
        launched_phases(&harness),
        ["generate"],
        "no later phase launched after stdout failed"
    );
    assert_eq!(out.seen, 2, "nothing is written after the failed write");
    assert!(
        err.is_empty(),
        "a stdout failure is not a stderr diagnostic"
    );
}

#[test]
fn collector_classifies_every_capture_state() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-umbrella-collector-");
    let good = dir.path().join("good.sarif");
    let bad = dir.path().join("bad.sarif");
    let missing = dir.path().join("missing.sarif");
    fs::write(
        &good,
        reports::render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), true)
            .expect("render"),
    )
    .expect("good capture");
    fs::write(&bad, b"{}").expect("bad capture");

    let mut collector = PhaseCollector::default();
    for phase in UMBRELLA_PHASES {
        collector.plan(phase, phase.name());
    }
    collector.record_exit(0, 1, PhaseKind::Tool);
    collector.require_capture(1, good.clone());
    collector.record_exit(1, 0, PhaseKind::Clean);
    collector.require_capture(2, bad.clone());
    collector.record_exit(2, 0, PhaseKind::Clean);
    collector.require_capture(3, missing.clone());
    collector.record_exit(3, 0, PhaseKind::Clean);
    collector.skip_remaining(String::new());
    collector.collect();

    assert_eq!(
        collector.collection_failures(),
        vec![
            ("lint", "sarif capture is malformed"),
            ("typecheck", "wrote no sarif capture"),
        ]
    );
    assert_eq!(
        collector.reasons(),
        vec![
            "generate failed".to_owned(),
            "lint sarif capture is malformed".to_owned(),
            "typecheck wrote no sarif capture".to_owned(),
        ]
    );
    assert!(!collector.complete());
    let document: Value = serde_json::from_str(&collector.document()).expect("JSON");
    assert_eq!(document["runs"].as_array().expect("runs").len(), 1);

    for path in [&good, &bad, &missing] {
        collector.cleanup();
        assert!(!path.exists(), "{path:?} deleted");
    }
}
