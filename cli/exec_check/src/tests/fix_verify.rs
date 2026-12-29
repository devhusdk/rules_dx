use super::super::Buffered;
use super::super::Verification;
use super::super::announce_verification_failure;
use super::super::deliver_verification;
use super::runners::EditAt;
use super::runners::FailAt;
use super::support::clean_results;
use super::support::fix_apply_format_edit_then_verify;
use super::support::launched_phases;
use super::support::partial_failure_harness;
use super::support::staged_runner;
use super::support::umbrella_invocation;
use super::support::verified_phases;
use crate::test_support::Harness;
use core::cell::Cell;
use dx_cli_testing::RENDERED_E0308;
use dx_cli_testing::applied_change;
use dx_cli_testing::change_effects;
use dx_cli_testing::check_kind;
use dx_cli_testing::event;
use dx_cli_testing::event_codes;
use dx_cli_testing::events_of_kind;
use dx_cli_testing::failed_action;
use dx_cli_testing::graph_rule;
use dx_cli_testing::intended_witness;
use dx_cli_testing::json_events;
use dx_cli_testing::next_steps;
use dx_cli_testing::plan_summaries;
use dx_cli_testing::stderr_file;
use dx_output::OutputMode;
use quality_result::proto::Convergence;
use std::fs;
use std::path::PathBuf;

const CLEAN_APPLY_LAUNCHES: [&str; 3] = ["generate", "format", "lint+typecheck"];

const VERIFIED_FORMAT_LAUNCHES: [&str; 6] = [
    "generate",
    "format",
    "lint+typecheck",
    "generate",
    "generate",
    "format",
];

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
        4,
        &["check", "--apply", "--output=json"],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "the apply pass wrote the validated edit"
    );
    let events = json_events(&out);
    assert_eq!(
        change_effects(&out),
        [applied_change("src/a.py")],
        "later phases see the written file and offer no edit: {out}"
    );
    assert_eq!(
        verified_phases(&events),
        Vec::<&str>::new(),
        "a clean verification stays silent: {out}"
    );
    assert_eq!(
        launched_phases(&harness),
        VERIFIED_FORMAT_LAUNCHES,
        "format wrote a file, so generate runs again after typecheck, then verification re-runs both: {out}"
    );
}

#[test]
fn a_lint_edit_is_built_before_typecheck_and_verified_in_one_build() {
    let harness = partial_failure_harness("umbrella-lint-edit");
    let edit = harness.staged_artifacts();
    let clean = clean_results(&edit);
    let mut staged = staged_runner(
        &harness,
        clean.clone(),
        Some(intended_witness("check", true, "", "")),
        7,
    );
    staged.apply_files = clean;
    let runner = EditAt {
        at: 2,
        files: edit,
        inner: staged,
        launches: Cell::new(0),
    };
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(change_effects(&out), [applied_change("src/a.py")], "{out}");
    assert_eq!(
        launched_phases(&harness),
        [
            "generate",
            "format",
            "lint+typecheck",
            "lint",
            "typecheck",
            "format",
            "generate",
            "generate",
            "format+lint"
        ],
        "lint builds the edited file and typecheck reads it, format runs on the edit, then one build verifies format and lint: {out}{err}"
    );
}

#[test]
fn check_apply_formats_what_lint_wrote() {
    for (compile_error, exit) in [(false, 0i32), (true, 1i32)] {
        let mut harness = partial_failure_harness("umbrella-format-after-lint");
        let linted = harness.staged_artifacts();
        let clean = clean_results(&linted);
        harness.write_source("src/a.py", "y = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![harness.replacement(b"z")]),
        ));
        let formatted = harness.staged_artifacts();
        harness.write_source("src/a.py", "x = 1\n");
        let mut staged = staged_runner(
            &harness,
            clean.clone(),
            Some(intended_witness("check", true, "", "")),
            7,
        );
        staged.apply_files = clean;
        let uri = stderr_file(&harness, "typecheck-rustc", RENDERED_E0308);
        let runner = EditAt {
            at: 5,
            files: formatted,
            inner: EditAt {
                at: 2,
                files: linted,
                inner: FailAt {
                    at: if compile_error { 4 } else { usize::MAX },
                    bep_line: failed_action("//app:bin", "c1", "Rustc", "out/bin", &uri),
                    code: 1,
                    inner: staged,
                    launches: Cell::new(0),
                },
                launches: Cell::new(0),
            },
            launches: Cell::new(0),
        };
        let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
        let (code, out, err) = harness.execute_with(&inv, &runner);
        assert_eq!(code, exit, "{out}{err}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"z = 1\n",
            "{out}{err}"
        );
        let started: Vec<String> = events_of_kind(&json_events(&out), "phase_started")
            .iter()
            .filter_map(|event| event["phase"].as_str().map(str::to_owned))
            .collect();
        assert_eq!(
            started,
            [
                "generate",
                "format",
                "lint",
                "typecheck",
                "rerun/format",
                "rerun/generate"
            ],
            "{out}{err}"
        );
    }
}

#[test]
fn check_apply_on_a_workspace_config_runs_every_phase_on_its_owners() {
    let mut harness = Harness::new("umbrella-config-scope-apply");
    harness.write_source(
        ".bazelrc",
        "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\n",
    );
    harness.write_source("tools/workspace/BUILD.bazel", "");
    harness.write_source("tools/workspace/clippy.toml", "");
    let owner = graph_rule(
        "//tools/workspace:lib",
        &["//tools/workspace:clippy.toml"],
        &[],
    );
    for _phase in ["format", "lint", "typecheck"] {
        harness.query.script_graph(core::slice::from_ref(&owner));
    }
    harness.query.stand_checks(&["//tools/workspace:lib"]);
    harness
        .query
        .stand_sources(0, &["//tools/workspace:clippy.toml"]);
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&[
        "check",
        "--apply",
        "tools/workspace/clippy.toml",
        "--output=text",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        plan_summaries(&out),
        [
            ("generate", "//tools/workspace:all"),
            ("format analysis", "//tools/workspace:lib"),
            ("lint analysis", "//tools/workspace:lib"),
            ("typecheck analysis", "//tools/workspace:lib"),
        ],
        "the config scope stands for its owners, never //...: {out}{err}"
    );
    assert_eq!(
        next_steps(&err),
        ["checked only the owners of tools/workspace/clippy.toml; \
             run `dx check` to re-check everything that reads it"],
        "every phase checks the same owners, so the notice prints once: {err}"
    );
}

#[test]
fn fix_apply_clean_runs_no_verification() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-clean-no-verify");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        launched_phases(&harness),
        CLEAN_APPLY_LAUNCHES,
        "no verification: {out}"
    );
}

#[test]
fn fix_apply_json_clean_emits_no_verify_events() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-clean-no-verify-json");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(verified_phases(&events), Vec::<&str>::new(), "{out}");
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(0i32)
    );
    assert_eq!(launched_phases(&harness), CLEAN_APPLY_LAUNCHES);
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
                .any(|arg| arg == "--output_groups=dx_results_unsafe,dx_skips")
        })
        .collect();
    assert_eq!(unsafe_builds.len(), 2, "{builds:?}");
    assert!(
        unsafe_builds
            .iter()
            .all(|argv| argv.iter().any(|arg| check_kind(arg).is_some()))
    );
}

#[test]
fn whole_repo_check_discards_the_analysis_state_of_its_build_phases_in_ci_or_when_the_heap_is_small_for_the_repo()
 {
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
    let labels = |count: usize| Some("//p:t\n".repeat(count));
    for (max_heap, targets, ci, discarding) in [
        ("", labels(1), false, true),
        ("1000MB\n", labels(1), false, true),
        ("4000MB\n", labels(100), false, false),
        ("4000MB\n", labels(40_000), false, true),
        ("4000MB\n", None, false, true),
        ("64000MB\n", None, false, false),
        ("64000MB\n", labels(1), true, true),
    ] {
        let case = format!(
            "{max_heap} {} {ci}",
            targets.as_ref().map_or(0, |listed| listed.lines().count())
        );
        let mut whole = Harness::umbrella_clean("umbrella-whole-repo-discard");
        whole.intended = Some(intended_witness("default", true, "", ""));
        whole.query.script_info(max_heap);
        whole.query.stand_targets(targets.as_deref());
        let (code, out, err) = whole.run_with_ci(&["check", "--apply", "--output=json"], ci);
        assert_eq!(code, 0i32, "{out}{err}");
        let builds = whole.build_argv.borrow();
        assert_eq!(builds.len(), 3, "{builds:?}");
        for argv in builds.iter() {
            let generate = argv.iter().any(|arg| arg == "run");
            assert_eq!(
                discards(argv),
                [discarding && !generate; 3],
                "{case} {argv:?}"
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
        4,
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
        launched_phases(&harness),
        VERIFIED_FORMAT_LAUNCHES,
        "verification stops after the first failing phase: {out}"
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
        4,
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
        buffered: Buffered::new(),
    };
    verification.buffered.forward(
        OutputMode::Json,
        "check",
        "verify/lint",
        (b"not an event\n", b""),
        0,
    );
    assert!(!verification.buffered.readable);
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
    assert_eq!(event_codes(&events), ["collection_failed"], "{out_6}");
    assert_eq!(
        event(&events, "error")["correlation"],
        serde_json::json!("check/verify/lint")
    );
}

#[test]
fn clean_verification_delivers_nothing() {
    let verification = Verification {
        failed_phase: None,
        skipped: vec![],
        apply_failed: vec![],
        verified: vec![],
        buffered: Buffered {
            out: b"buffered out\n".to_vec(),
            err: b"buffered err\n".to_vec(),
            ..Buffered::new()
        },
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
        (
            &["check", "//test:corpus", "--output=text"][..],
            &["generate", "format+lint+typecheck"][..],
        ),
        (&["check", "--apply"], &CLEAN_APPLY_LAUNCHES[..]),
    ] {
        let mut harness = Harness::new("umbrella-unstable");
        harness.query.stand_sources(0, &["//src:a.py"]);
        harness.write_source("src/a.py", "x = 1\n");
        let bytes = oscillating(&harness);
        drop(harness.results.insert("//test:corpus".to_owned(), bytes));
        let (code, out, err) = harness.run(words);
        assert_eq!(code, 1i32, "{words:?}: {out}{err}");
        assert!(err.contains(NOT_CONVERGED), "{words:?}: {err}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"x = 1\n",
            "{words:?} keeps the source bytes"
        );
        assert_eq!(launched_phases(&harness), launches, "{words:?}: {out}");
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
        4,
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
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before lint went stale"
    );
    assert_eq!(
        launched_phases(&harness),
        [
            "generate",
            "format",
            "lint+typecheck",
            "typecheck",
            "format"
        ],
        "format is re-checked after the apply; stale lint is not: {out}"
    );
}
