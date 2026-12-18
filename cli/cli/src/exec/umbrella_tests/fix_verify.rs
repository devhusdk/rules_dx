use super::super::Verification;
use super::super::announce_verification_failure;
use super::super::deliver_verification;
use super::super::forward_phase;
use super::support::fix_apply_format_edit_then_verify;
use crate::exec::test_support::Harness;
use crate::exec::test_support::event;
use crate::exec::test_support::intended_witness;
use crate::exec::test_support::json_events;
use dx_output::OutputMode;
use dx_plan::plan::GENERATE_ENV_INTENDED;
use quality_result::proto::Convergence;
use std::fs;
use std::path::PathBuf;

const NOT_CONVERGED: &str = "dx: not_converged: //test:corpus did not converge: \
                             OSCILLATION after 2 round(s) of lint-tool";

#[test]
fn fix_apply_verifies_quality_apply_with_clean_recheck() {
    let mut harness = Harness::new("umbrella-fix-verify");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "the apply pass wrote the validated edit"
    );
    assert!(out.contains("Applied 1 file(s)."), "{out}");
    assert!(
        !err.contains("Not applied"),
        "later phases see the written file and offer no edit: {err}"
    );
    assert_eq!(
        out.matches("Running format analysis for //...").count(),
        1,
        "a clean verification stays silent: {out}"
    );
    assert_eq!(
        out.matches("Running generate").count(),
        2,
        "format wrote a file, so generate runs again after typecheck: {out}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        7,
        "five apply launches plus generate and format verification"
    );
}

#[test]
fn check_apply_workspace_config_scope_keeps_the_write_limit() {
    let mut harness = Harness::new("umbrella-config-scope-apply");
    harness.write_source(
        ".bazelrc",
        "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\n",
    );
    harness.write_source("tools/workspace/BUILD.bazel", "");
    harness.write_source("tools/workspace/clippy.toml", "");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &[
            "check",
            "--apply",
            "tools/workspace/clippy.toml",
            "--output=text",
        ],
    );
    assert!(
        !out.contains("Running format analysis for //..."),
        "{code} {out}{err}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n",
        "an unrelated file stays unchanged"
    );
    assert!(
        err.matches("next: checked only").count() <= 1,
        "the notice prints once per command: {err}"
    );
    assert!(!out.contains("Applied 1 file(s)."), "{out}");
}

#[test]
fn fix_apply_clean_runs_no_verification() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-clean-no-verify");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        out.matches("Running format analysis for //...").count(),
        1,
        "{out}"
    );
    assert_eq!(out.matches("Running generate").count(), 1, "{out}");
    assert_eq!(
        harness.seen_env.borrow().len(),
        4,
        "four apply launches and no verification"
    );
}

#[test]
fn fix_apply_json_clean_emits_no_verify_events() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-clean-no-verify-json");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert!(
        events.iter().all(|event| !event["correlation"]
            .as_str()
            .is_some_and(|correlation| correlation.starts_with("verify/"))),
        "{out}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(0i32)
    );
    assert_eq!(harness.seen_env.borrow().len(), 4);
}

#[test]
fn check_apply_unsafe_reaches_the_quality_phases() {
    let mut harness = Harness::umbrella_clean("umbrella-unsafe");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--unsafe", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        json_events(&out)[0]["unsafe_fixes"],
        serde_json::json!(true)
    );
    let builds = harness.build_argv.borrow();
    let unsafe_builds: Vec<&Vec<String>> = builds
        .iter()
        .filter(|argv| {
            argv.iter()
                .any(|arg| arg == "--aspects_parameters=unsafe_fixes=true")
        })
        .collect();
    assert_eq!(unsafe_builds.len(), 3, "{builds:?}");
    assert!(
        unsafe_builds
            .iter()
            .all(|argv| argv.iter().any(|arg| arg.starts_with("--aspects=")))
    );
}

#[test]
fn whole_repo_check_discards_the_analysis_state_of_its_build_phases_on_a_small_heap() {
    let discards = |argv: &[String]| {
        [
            "--notrack_incremental_state",
            "--nokeep_state_after_build",
            "--discard_analysis_cache",
        ]
        .iter()
        .map(|flag| argv.iter().any(|arg| arg == flag))
        .collect::<Vec<bool>>()
    };
    for (max_heap, discarding) in [("", true), ("8000MB\n", true), ("64000MB\n", false)] {
        let mut whole = Harness::umbrella_clean("umbrella-whole-repo-discard");
        whole.intended = Some(intended_witness("default", true, "", ""));
        whole.query.script_info(max_heap);
        let (code, out, err) = whole.run(&["check", "--apply", "--output=json"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            whole
                .query
                .info_calls
                .borrow()
                .iter()
                .any(|argv| argv.last().map(String::as_str) == Some("max-heap-size")),
            "{max_heap}"
        );
        let builds = whole.build_argv.borrow();
        assert_eq!(builds.len(), 4, "{builds:?}");
        for argv in builds.iter() {
            let generate = argv.iter().any(|arg| arg == "run");
            assert_eq!(
                discards(argv),
                [discarding && !generate; 3],
                "{max_heap}{argv:?}"
            );
        }
        assert!(
            builds
                .iter()
                .any(|argv| argv.iter().any(|arg| arg == "run")),
            "{builds:?}"
        );
    }
    let scoped = Harness::umbrella_findings("umbrella-scoped-keeps-analysis");
    let (_, out_2, err_2) = scoped.run(&["check", "//test:corpus", "--output=text"]);
    let scoped_builds = scoped.build_argv.borrow();
    assert!(!scoped_builds.is_empty(), "{out_2}{err_2}");
    for argv in scoped_builds.iter() {
        assert_eq!(discards(argv), [false, false, false], "{argv:?}");
    }
}

#[test]
fn fix_apply_fails_when_verification_finds_drift() {
    let mut harness = Harness::new("umbrella-fix-verify-fails");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let drift = harness.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![harness.replacement(b"y")],
    );
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), drift.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "only the apply pass writes; verification never does"
    );
    assert!(
        err.contains("dx: verification_failed: format failed verification after apply"),
        "{err}"
    );
    assert!(
        !err.contains("verification skipped"),
        "lint and typecheck touched nothing, so none is left to skip: {err}"
    );
    assert_eq!(
        out.matches("Running format analysis for //...").count(),
        2,
        "apply ran format, then verification re-ran it: {out}"
    );
    assert_eq!(
        out.matches("Running lint analysis for //...").count(),
        1,
        "verification stops after the first failing phase: {out}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        7,
        "five apply launches plus generate and format verification"
    );
}

#[test]
fn fix_apply_json_reports_verification_failure() {
    let mut harness = Harness::new("umbrella-fix-verify-json");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let drift = harness.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![harness.replacement(b"y")],
    );
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), drift.clone())
        })
        .collect();
    let (code, out, _) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=json"],
    );
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(events.first().expect("first")["mode"], "default");
    let failure = event(&events, "error");
    assert_eq!(failure["code"], serde_json::json!("verification_failed"));
    assert_eq!(failure["phase"], serde_json::json!("format"));
    assert_eq!(failure["correlation"], serde_json::json!("check/format"));
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(1i32)
    );
}

#[test]
fn verification_failure_names_the_skipped_phases() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    announce_verification_failure(
        &mut out,
        &mut err,
        OutputMode::Json,
        "check",
        "format",
        &["lint", "typecheck"],
    )
    .expect("announced");
    let err_8 = String::from_utf8(err).expect("stderr");
    assert!(
        err_8.contains("dx: verification_failed: format failed verification after apply"),
        "{err_8}"
    );
    assert!(
        err_8.contains("verification skipped for lint, typecheck"),
        "{err_8}"
    );
    let events = json_events(&String::from_utf8(out).expect("stdout"));
    assert_eq!(events[0]["code"], serde_json::json!("verification_failed"));
    assert_eq!(events[0]["phase"], serde_json::json!("format"));
}

#[test]
fn verification_collection_failure_is_shown_without_a_failed_phase() {
    let mut verification = Verification {
        failed_phase: None,
        skipped: vec![],
        apply_failed: vec![],
        verified: vec![],
        out: vec![],
        err: vec![],
        readable: true,
        ended: None,
    };
    let forwarded = forward_phase(
        &mut verification.out,
        &mut verification.err,
        OutputMode::Json,
        ("check", "check"),
        "verify/lint",
        (b"not an event\n", b""),
        0,
    );
    assert_eq!(forwarded, Ok(false));
    verification.readable = false;
    let (mut out, mut err) = (Vec::new(), Vec::new());
    deliver_verification(&mut out, &mut err, OutputMode::Json, "check", &verification)
        .expect("delivered");
    let err_7 = String::from_utf8(err).expect("utf8");
    assert!(
        err_7.contains("dx: collection_failed: verify/lint wrote an unreadable event"),
        "{err_7}"
    );
    let out_6 = String::from_utf8(out).expect("utf8");
    let events = json_events(&out_6);
    let failures: Vec<_> = events
        .iter()
        .filter(|event| event["event"] == "error")
        .collect();
    assert_eq!(failures.len(), 1, "{out_6}");
    assert_eq!(failures[0]["code"], serde_json::json!("collection_failed"));
    assert_eq!(
        failures[0]["correlation"],
        serde_json::json!("check/verify/lint")
    );
    assert!(!out_6.contains("verification_failed"), "{out_6}");
}

#[test]
fn clean_verification_delivers_nothing() {
    let verification = Verification {
        failed_phase: None,
        skipped: vec![],
        apply_failed: vec![],
        verified: vec![],
        out: b"buffered out\n".to_vec(),
        err: b"buffered err\n".to_vec(),
        readable: true,
        ended: None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    deliver_verification(&mut out, &mut err, OutputMode::Json, "check", &verification)
        .expect("delivered");
    assert!(out.is_empty() && err.is_empty());
}

fn oscillating(harness: &Harness) -> Vec<u8> {
    let mut result = quality_result::decode_validated(&harness.valid_result(vec![], vec![]))
        .expect("valid result");
    result.convergence = Convergence::Oscillation as i32;
    result.completed_rounds = 2;
    quality_result::encode_validated(&result).expect("encode")
}

#[test]
fn check_and_fix_keep_going_after_a_diagnostic_free_unstable_phase() {
    for (words, launches) in [
        (&["check", "//test:corpus", "--output=text"][..], 2),
        (&["check", "--apply"], 4),
    ] {
        let mut harness = Harness::new("umbrella-unstable");
        harness.query.stand_sources(0, &["//src:a.py"]);
        harness.write_source("src/a.py", "x = 1\n");
        let bytes = oscillating(&harness);
        drop(harness.results.insert("//test:corpus".to_owned(), bytes));
        let (code, out, err) = harness.run(words);
        assert_eq!(code, 1i32, "{words:?}: {out}{err}");
        assert!(err.contains(NOT_CONVERGED), "{words:?}: {err}");
        assert!(out.contains("Running lint analysis"), "{words:?}: {out}");
        assert!(out.contains("Running generate"), "{words:?}: {out}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"x = 1\n",
            "{words:?} keeps the source bytes"
        );
        assert_eq!(harness.seen_env.borrow().len(), launches, "{words:?}");
    }
}

#[test]
fn check_json_forwards_the_unstable_producer() {
    let mut harness = Harness::new("umbrella-unstable-json");
    harness.query.stand_sources(0, &["//src:a.py"]);
    harness.write_source("src/a.py", "x = 1\n");
    let bytes = oscillating(&harness);
    drop(harness.results.insert("//test:corpus".to_owned(), bytes));
    let (code, out, _) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let failure = events
        .iter()
        .find(|event| event["event"] == "error" && event["correlation"] != "check/generate")
        .expect("error event");
    assert_eq!(failure["code"], "not_converged");
    assert_eq!(
        failure["message"],
        "//test:corpus did not converge: OSCILLATION after 2 round(s) of lint-tool"
    );
    assert_eq!(events.last().expect("last")["exit_code"], 1i32);
}

#[test]
fn fix_apply_verification_fails_on_an_unstable_recheck() {
    let mut harness = Harness::new("umbrella-fix-verify-unstable");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let unstable =
        quality_result::decode_validated(&Harness::result_full(vec![], vec![], vec![], vec![]))
            .map(|mut result| {
                result.convergence = Convergence::Oscillation as i32;
                result.completed_rounds = 2;
                quality_result::encode_validated(&result).expect("encode")
            })
            .expect("valid result");
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), unstable.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "the stable apply pass wrote its edit"
    );
    assert!(err.contains(NOT_CONVERGED), "{err}");
    assert!(
        err.contains("dx: verification_failed: format failed verification after apply"),
        "{err}"
    );
    assert!(
        !err.contains("verification skipped"),
        "lint and typecheck touched nothing, so none is left to skip: {err}"
    );
}

#[test]
fn fix_keeps_going_when_a_later_phase_goes_stale() {
    let harness = Harness::umbrella_findings("umbrella-stale");
    let (code, out, _) = harness.run(&["check", "--apply", "--output=text"]);
    assert_eq!(code, 1i32, "{out}");
    assert!(out.contains("Running format analysis for //..."), "{out}");
    assert!(out.contains("Running lint analysis for //..."), "{out}");
    assert!(out.contains("Running typecheck analysis"), "{out}");
    assert!(out.contains("Running generate"), "{out}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before lint went stale"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        5,
        "every phase launches once, then format is re-checked; stale lint is not"
    );
    assert!(
        harness.seen_env.borrow().iter().flatten().any(|entry| {
            let key = &entry.0;
            key == GENERATE_ENV_INTENDED
        }),
        "generate dispatch ran"
    );
}
