use super::super::CaptureState;
use super::super::PhaseCollector;
use super::super::UMBRELLA_PHASES;
use super::super::parse_capture;
use super::super::test_phase_kind;
use super::runners::Rewrite;
use super::support::capture_path;
use super::support::fail_shared_build_under;
use super::support::merged_runs;
use super::support::staged_runner;
use super::support::umbrella_invocation;
use super::support::umbrella_with_broken_capture;
use super::support::without_phase_noise;
use crate::exec::test_support::Harness;
use crate::exec::test_support::TYPECHECK_ASPECT;
use crate::exec::test_support::event;
use crate::exec::test_support::events_of_kind;
use crate::exec::test_support::intended_witness;
use crate::exec::test_support::json_events;
use alloc::collections::BTreeMap;
use core::cell::Cell;
use dx_exec_core::common::CODE_COLLECTION_FAILED;
use dx_exec_core::common::PhaseKind;
use dx_plan::reports;
use dx_process::ChildStatus;
use dx_process::Runner;
use serde_json::Value;
use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;

struct RewriteCapture<R> {
    capture: PathBuf,
    done: Cell<bool>,
    inner: R,
    rewrite: Rewrite,
}

impl<R: Runner> Runner for RewriteCapture<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if !self.done.get() && self.capture.exists() {
            self.done.set(true);
            self.rewrite.apply(&self.capture);
        }
        Ok(status)
    }
}

#[test]
fn check_missing_capture_reports_an_incomplete_json_document() {
    let (harness, code, out, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-missing-capture-json"),
        Rewrite::Remove,
        &[
            "check",
            "//test:corpus",
            "--output=json",
            "--report=sarif=out.sarif",
        ],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let failure = event(&events, "error");
    assert_eq!(failure["code"], serde_json::json!(CODE_COLLECTION_FAILED));
    assert_eq!(
        failure["message"],
        serde_json::json!("lint wrote no sarif capture")
    );
    assert_eq!(failure["phase"], serde_json::json!("lint"));
    assert_eq!(failure["correlation"], serde_json::json!("check/lint"));
    assert_eq!(
        events_of_kind(&events, "report")
            .last()
            .expect("umbrella report")["results_complete"],
        serde_json::json!(false)
    );
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
    assert_eq!(merged_runs(&harness).len(), 1, "{out}");
}

#[test]
fn check_unreadable_capture_fails_the_run() {
    let (harness, code, out, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-unreadable-capture"),
        Rewrite::Block,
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
        "dx: collection_failed: lint sarif capture is unreadable\n",
        "{err}"
    );
    assert!(
        out.contains("(incomplete: lint sarif capture is unreadable)"),
        "{out}"
    );
    assert_eq!(merged_runs(&harness).len(), 1, "{out}");
}

#[test]
fn fix_apply_mode_shares_the_same_capture_collector() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-missing-capture");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let runner = staged_runner(
        &harness,
        staged,
        Some(intended_witness("check", true, "", "")),
        4,
    );
    let capture = capture_path(&harness, "lint", 2);
    let breaking = RewriteCapture {
        inner: runner,
        capture,
        rewrite: Rewrite::Remove,
        done: Cell::new(false),
    };
    let inv = umbrella_invocation(
        &harness,
        &[
            "check",
            "--apply",
            "--output=text",
            "--report=sarif=out.sarif",
        ],
    );
    let (code, out, err) = harness.execute_with(&inv, &breaking);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        without_phase_noise(&err),
        "dx: collection_failed: lint wrote no sarif capture\n",
        "{err}"
    );
    assert!(
        out.contains("Running generate for //..."),
        "apply mode still runs every phase: {out}"
    );
    assert_eq!(
        out.lines().last().expect("last line"),
        "Wrote sarif report to out.sarif (incomplete: lint wrote no sarif capture)."
    );
    assert_eq!(merged_runs(&harness).len(), 1, "{out}");
}

#[test]
fn check_malformed_capture_fails_the_run() {
    for (name, payload) in [
        ("not json at all", &b"{not json"[..]),
        ("an empty document", &b"{}"[..]),
        ("a document without runs", &br#"{"version":"2.1.0"}"#[..]),
        (
            "a document whose runs are not an array",
            &br#"{"version":"2.1.0","runs":{}}"#[..],
        ),
        (
            "a run without a tool",
            &br#"{"version":"2.1.0","runs":[{"nope":1}]}"#[..],
        ),
        (
            "a tool without a driver",
            &br#"{"version":"2.1.0","runs":[{"tool":{}}]}"#[..],
        ),
        (
            "a driver without a name",
            &br#"{"version":"2.1.0","runs":[{"tool":{"driver":{}}}]}"#[..],
        ),
        ("a bare JSON array", &b"[]"[..]),
    ] {
        let (harness, code, out, err) = umbrella_with_broken_capture(
            Harness::umbrella_clean(&format!("umbrella-malformed-{name}")),
            Rewrite::Bytes(payload),
            &[
                "check",
                "//test:corpus",
                "--output=text",
                "--report=sarif=out.sarif",
            ],
        );
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        assert_eq!(
            without_phase_noise(&err),
            "dx: collection_failed: lint sarif capture is malformed\n",
            "{name}: {err}"
        );
        assert_eq!(merged_runs(&harness).len(), 1, "{name}: {out}");
    }
}

#[test]
fn check_merged_document_is_deterministic() {
    let (harness, code, _, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-deterministic"),
        Rewrite::Bytes(br#"{"version":"2.1.0","runs":[{"nope":1}]}"#),
        &[
            "check",
            "//test:corpus",
            "--output=text",
            "--report=sarif=out.sarif",
        ],
    );
    assert_eq!(code, 1i32, "{err}");
    let first = fs::read(harness.workspace.join("out.sarif")).expect("first");
    let (code_4, _, err_4) = harness.run(&[
        "check",
        "//test:corpus",
        "--output=text",
        "--report=sarif=out.sarif",
    ]);
    assert_eq!(code_4, 0i32, "{err_4}");
    let complete = fs::read(harness.workspace.join("out.sarif")).expect("second");
    assert_eq!(merged_runs(&harness).len(), 2);
    assert_ne!(first, complete, "the broken run never reaches the document");
}

#[test]
fn umbrella_broken_pipe_stdout_fails_with_141() {
    let harness = Harness::umbrella_clean("umbrella-broken-pipe");
    let inv = umbrella_invocation(
        &harness,
        &[
            "check",
            "//test:corpus",
            "--output=text",
            "--report=sarif=out.sarif",
        ],
    );
    let runner = harness.runner();
    let mut out = dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe);
    let mut err = Vec::new();
    assert_eq!(
        harness.run_streams(&inv, &runner, &mut out, &mut err),
        141i32
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        1,
        "a broken phase stream stops the run after the phase that filled it"
    );
    assert!(
        !harness.workspace.join("out.sarif").exists(),
        "no report is announced or written after stdout breaks"
    );
}

#[test]
fn collector_merges_a_complete_run_deterministically() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-umbrella-collector-complete-");
    let captures: Vec<PathBuf> = ["lint", "typecheck"]
        .iter()
        .map(|name| {
            let path = dir.path().join(format!("{name}.sarif"));
            fs::write(
                &path,
                reports::render_sarif(&[format!("{name}-tool")], &[], &BTreeMap::new(), true)
                    .expect("render"),
            )
            .expect("capture");
            path
        })
        .collect();

    let mut collector = PhaseCollector::default();
    for (index, phase) in UMBRELLA_PHASES.iter().enumerate() {
        collector.plan(*phase, phase.name());
        if let Some(path) = index.checked_sub(2).and_then(|at| captures.get(at)) {
            collector.require_capture(index, path.clone());
        }
        collector.record_exit(index, 0, PhaseKind::Clean);
    }
    collector.collect();
    assert!(collector.complete(), "{:?}", collector.reasons());
    assert!(
        collector.collection_failures().is_empty(),
        "{:?}",
        collector.collection_failures()
    );
    assert!(collector.skipped().is_empty(), "{:?}", collector.skipped());
    assert_eq!(collector.reasons(), Vec::<String>::new());
    let document = collector.document();
    assert_eq!(document, collector.document(), "same input, same bytes");
    let parsed: Value = serde_json::from_str(&document).expect("JSON");
    let runs = parsed["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["tool"]["driver"]["name"], "lint-tool");
    assert_eq!(runs[1]["tool"]["driver"]["name"], "typecheck-tool");
}

#[test]
fn phase_kind_maps_each_bazel_exit() {
    let cases = [
        (0i32, true, false, PhaseKind::Clean),
        (3i32, true, false, PhaseKind::Findings),
        (3i32, false, false, PhaseKind::Incomplete),
        (1i32, false, false, PhaseKind::Incomplete),
        (1i32, true, false, PhaseKind::Incomplete),
        (2i32, false, false, PhaseKind::Selection),
        (4i32, true, false, PhaseKind::Selection),
        (8i32, false, false, PhaseKind::Cancelled),
        (36i32, false, false, PhaseKind::Tool),
        (36i32, false, true, PhaseKind::Host),
        (33i32, false, false, PhaseKind::Host),
        (141i32, true, false, PhaseKind::Tool),
        (1i32, false, true, PhaseKind::Host),
        (1i32, true, true, PhaseKind::Host),
        (0i32, true, true, PhaseKind::Clean),
    ];
    for (code, complete, host, kind) in cases {
        assert_eq!(
            test_phase_kind(code, complete, host),
            kind,
            "{code} {complete} {host}"
        );
    }
}

#[test]
fn collector_ignores_a_capture_a_failed_phase_never_owed() {
    let mut collector = PhaseCollector::default();
    for phase in UMBRELLA_PHASES {
        collector.plan(phase, phase.name());
    }
    collector.record_exit(0, 0, PhaseKind::Clean);
    collector.require_capture(1, PathBuf::from("/nonexistent/format.sarif"));
    collector.record_exit(1, 1, PhaseKind::Tool);
    collector.skip_remaining(String::new());
    collector.collect();
    assert_eq!(collector.collection_failures(), Vec::new());
    assert_eq!(
        collector.reasons(),
        vec![
            "format failed".to_owned(),
            "lint skipped".to_owned(),
            "typecheck skipped".to_owned(),
        ]
    );
    assert_eq!(collector.skipped(), vec!["lint", "typecheck"]);
    collector.cleanup();
}

#[test]
fn check_failure_after_findings_keeps_both_facts() {
    let harness = Harness::umbrella_findings("umbrella-failure-after-findings");
    let runner = fail_shared_build_under(&harness, TYPECHECK_ASPECT, 1);
    let inv = umbrella_invocation(
        &harness,
        &[
            "check",
            "//test:corpus",
            "--output=text",
            "--report=sarif=out.sarif",
        ],
    );
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(
            "dx: phases: generate failed, format findings, lint findings, typecheck failed"
        ),
        "{err}"
    );
    assert!(
        out.contains("(incomplete: generate failed, typecheck failed)"),
        "{out}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and the shared build"
    );
    assert_eq!(
        merged_runs(&harness).len(),
        2,
        "lint and the failed typecheck each wrote a capture"
    );
}

#[test]
fn parse_capture_keeps_only_well_formed_documents() {
    let document = reports::render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), true)
        .expect("render");
    let parsed = parse_capture(document.as_bytes()).expect("round trip");
    assert_eq!(parsed["version"], serde_json::json!("2.1.0"));
    assert_eq!(parse_capture(b"   "), Err(CaptureState::Malformed));
    assert_eq!(parse_capture(b"null"), Err(CaptureState::Malformed));
    assert_eq!(
        parse_capture(br#"{"runs":[],"$schema":"x"}"#),
        Err(CaptureState::Malformed),
        "a run needs a tool"
    );
    assert_eq!(
        parse_capture(br#"{"runs":[]}"#),
        Err(CaptureState::Malformed),
        "a document without a version is not SARIF 2.1.0"
    );
}
