use super::runners::FailFrom;
use super::runners::Rewrite;
use super::support::SHARED_BUILD_LAUNCHES;
use super::support::capture_path;
use super::support::launched_phases;
use super::support::merged_runs;
use super::support::umbrella_invocation;
use super::support::umbrella_with_broken_capture;
use super::support::{collection_failed, without_phase_noise};
use crate::exec::test_support::Harness;
use crate::exec::test_support::events_of_kind;
use crate::exec::test_support::json_events;
use core::cell::Cell;
use dx_error::notice::NoticeCode;

#[test]
fn check_reports_a_full_disk_once_and_skips_the_later_phases() {
    let mut harness = Harness::umbrella_clean("umbrella-disk-full");
    harness.free_disk_bytes = Some(1 << 20i32);
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let runner = FailFrom {
        inner: harness.runner(),
        from: 1,
        to: None,
        code: 36,
        launches: Cell::new(0),
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 36i32, "{out}{err}");
    assert!(err.contains("dx: disk_full: "), "{err}");
    assert!(!err.contains("analysis_failed"), "{err}");
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(errors[0]["code"], serde_json::json!("disk_full"));
    assert_eq!(errors[0]["cause"], serde_json::json!("host"));
    assert_eq!(errors[0]["correlation"], serde_json::json!("check/format"));
    let skipped: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == serde_json::json!("umbrella_phase_skipped"))
        .filter_map(|notice| notice["message"].as_str())
        .collect();
    assert_eq!(
        skipped,
        vec![
            "lint skipped after format failed to run its tools",
            "typecheck skipped after format failed to run its tools"
        ]
    );
}

#[test]
fn check_json_names_every_skipped_phase() {
    let mut harness = Harness::umbrella_clean("umbrella-skip-events");
    harness.free_disk_bytes = Some(1 << 20i32);
    let runner = FailFrom {
        inner: harness.runner(),
        from: 1,
        to: None,
        code: 36,
        launches: Cell::new(0),
    };
    let inv = umbrella_invocation(
        &harness,
        &[
            "check",
            "//test:corpus",
            "--output=json",
            "--report=sarif=out.sarif",
        ],
    );
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 36i32, "{out}{err}");
    let events = json_events(&out);
    let skipped: Vec<(&str, &str)> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] != "disk_low")
        .map(|notice| {
            (
                notice["code"].as_str().expect("code"),
                notice["message"].as_str().expect("message"),
            )
        })
        .collect();
    assert_eq!(
        skipped,
        vec![
            (
                NoticeCode::UmbrellaPhaseSkipped.name(),
                "lint skipped after format failed to run its tools"
            ),
            (
                NoticeCode::UmbrellaPhaseSkipped.name(),
                "typecheck skipped after format failed to run its tools"
            )
        ]
    );
    for notice in events_of_kind(&events, "notice")
        .into_iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
    {
        assert_eq!(notice["related_command"], serde_json::json!("check"));
        assert!(notice["correlation"].is_string(), "{notice}");
    }
    assert_eq!(
        events_of_kind(&events, "report")
            .last()
            .expect("umbrella report")["results_complete"],
        serde_json::json!(false)
    );
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(36i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "unsafe work never starts"
    );
}

#[test]
fn check_missing_capture_fails_the_run_and_keeps_valid_partial_runs() {
    let (harness, code, out, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-missing-capture"),
        Rewrite::Remove,
        &[
            "check",
            "//test:corpus",
            "--output=text",
            "--report=sarif=out.sarif",
        ],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        without_phase_noise(&err),
        collection_failed("lint wrote no sarif capture"),
        "{err}"
    );
    assert_eq!(
        out.lines().last().expect("last line"),
        "Wrote sarif report to out.sarif (incomplete: lint wrote no sarif capture)."
    );
    for phase in ["format", "lint", "typecheck", "generate"] {
        let marker = match phase {
            "generate" => "Running generate for //test:corpus",
            _ => &format!("Running {phase} analysis for //test:corpus"),
        };
        assert!(out.contains(marker), "{phase} ran: {out}");
    }
    let runs = merged_runs(&harness);
    assert_eq!(
        runs.len(),
        1,
        "the typecheck capture still lands in the merged document"
    );
    assert!(
        !capture_path(&harness, "lint", 2).exists(),
        "the capture is deleted even when it was never written"
    );
}
