use super::support::SHARED_BUILD_LAUNCHES;
use super::support::fix_apply_with_staged_verify;
use super::support::launched_phases;
use super::support::start_from_empty_commit;
use crate::test_support::Harness;
use dx_cli_testing::build_metrics_line;
use dx_cli_testing::event_codes;
use dx_cli_testing::events_of_kind;
use dx_cli_testing::finished_actions;
use dx_cli_testing::generated_files;
use dx_cli_testing::intended_modify;
use dx_cli_testing::intended_witness;
use dx_cli_testing::intended_witness_failed;
use dx_cli_testing::json_events;
use dx_cli_testing::plan_summaries;
use dx_cli_testing::stderr_diagnostics;
use serde_json::Value;
use std::fs;

const BUILD_OUTPUT: (&str, &str) = (
    "build_output_in_change",
    "build output in change: cli/target/debug/dx: build output under cli/target/",
);

const ANALYSES: [&str; 3] = ["format analysis", "lint analysis", "typecheck analysis"];

fn phase_lines(err: &str) -> Vec<(&str, &str)> {
    err.lines()
        .filter_map(|line| line.strip_prefix("dx: phase ")?.split_once(": "))
        .collect()
}

fn bes_urls(err: &str) -> Vec<&str> {
    err.lines()
        .filter_map(|line| line.strip_prefix("dx: BES results: "))
        .collect()
}

fn phase_outcomes(err: &str) -> Vec<&str> {
    err.lines()
        .filter_map(|line| line.strip_prefix("dx: phases: "))
        .collect()
}

const BES_EVENTS: &str = concat!(
    r#"{"id":{"started":{}},"started":{"uuid":"inv-42"}}"#,
    "\n",
    r#"{"id":{"optionsParsed":{}},"optionsParsed":{"cmdLine":["--bes_backend=grpcs://bes.example.com","--bes_header=x-api-key=hunter2","--bes_results_url=https://app.example.com/invocation/"]}}"#,
);

#[test]
fn check_rejects_build_output_and_names_the_file() {
    let harness = Harness::umbrella_clean("umbrella-check-build-output");
    harness.write_source("cli/target/debug/dx", "binary");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(stderr_diagnostics(&err), [BUILD_OUTPUT], "{err}");
    assert_eq!(plan_summaries(&out), [], "{out}");
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

fn dirty_build_output(name: &str) -> Harness {
    let harness = Harness::umbrella_clean(name);
    harness.write_source("cli/target/debug/dx", "binary");
    harness
}

#[test]
fn check_json_reports_build_output_before_finishing() {
    let harness = dirty_build_output("umbrella-check-json-build-output");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let error = events
        .iter()
        .position(|event| event["code"] == "build_output_in_change")
        .unwrap_or_else(|| panic!("{out}"));
    let last = events.len() - 1;
    assert!(error < last, "{out}");
    assert_eq!(events[last]["event"], "command_finished");
    assert_eq!(events[last]["exit_code"], 1i32);
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn check_ignores_source_named_target_committed_on_main() {
    let harness = Harness::umbrella_clean("umbrella-check-source-target");
    let root = harness.workspace.clone();
    let git = |args: &[&str]| {
        drop(dx_test_git::git_ok(&root, &root, args));
    };
    let _base = start_from_empty_commit(&harness);
    harness.write_source("src/x/target/Foo.java", "class Foo {}");
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        plan_summaries(&out),
        ["generate", ANALYSES[0], ANALYSES[1], ANALYSES[2]].map(|work| (work, "//test:corpus")),
        "{out}"
    );
}

#[test]
fn check_rejects_build_output_committed_since_the_base() {
    let harness = Harness::umbrella_clean("umbrella-check-committed-output");
    let root = harness.workspace.clone();
    let git = |args: &[&str]| dx_test_git::git_ok(&root, &root, args);
    let base = start_from_empty_commit(&harness);
    harness.write_source("cli/target/debug/dx", "binary");
    drop(git(&["add", "-f", "-A"]));
    drop(git(&["commit", "-q", "-m", "oops"]));
    harness.query.script_checkout_git(0, "true\n");
    harness.query.script_git(0, "origin/main\n");
    harness.query.script_git(0, &format!("{base}\n"));
    harness.query.script_git(0, &format!("{base}\n"));
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(stderr_diagnostics(&err), [BUILD_OUTPUT], "{err}");
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn check_reports_a_git_failure_from_the_build_output_check() {
    let harness = Harness::umbrella_clean("umbrella-check-git-failed");
    fs::write(harness.workspace.join(".git/index"), b"garbage").expect("index");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 36i32, "{out}{err}");
    assert_eq!(
        event_codes(&json_events(&out)),
        ["build_output_git_failed"],
        "{out}"
    );
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn check_clean_runs_every_phase_in_order() {
    let harness = Harness::umbrella_clean("umbrella-check-clean");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        plan_summaries(&out),
        ["generate", ANALYSES[0], ANALYSES[1], ANALYSES[2]].map(|work| (work, "//test:corpus")),
        "{out}"
    );
    assert_eq!(
        err.lines()
            .filter(|line| !line.starts_with("dx: "))
            .collect::<Vec<_>>(),
        ANALYSES.map(|_| "no findings in 1 target(s)"),
        "each analysis phase reports its result: {err}"
    );
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and one quality build shared by the other phases"
    );
}

#[test]
fn check_json_counts_the_shared_quality_build_once() {
    let mut harness = Harness::umbrella_clean("umbrella-check-actions");
    harness.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let phases: Vec<&Value> = events
        .iter()
        .filter(|event| event["event"] == "phase_finished" && event.get("actions").is_some())
        .collect();
    assert_eq!(phases.len(), 1, "{out}");
    assert_eq!(phases[0]["phase"], "format", "{out}");
    let counts = serde_json::json!({"created": 10i32, "executed": 4i32, "cache_hits": {"disk": 2i32, "remote": 3i32, "local": 5i32}, "processes": {"total": 9i32, "by_kind": {"disk cache hit": 2i32, "linux-sandbox": 4i32, "remote cache hit": 3i32}}});
    assert_eq!(phases[0]["actions"], counts, "{out}");
    assert_eq!(finished_actions(&out), Some(counts));
}

fn bes_harness(name: &str) -> Harness {
    let mut harness = Harness::umbrella_clean(name);
    harness.build_metrics = Some(format!(
        "{BES_EVENTS}\n{}",
        build_metrics_line(10, 9, 2, 3, 5)
    ));
    harness
}

#[test]
fn check_text_prints_the_bes_url_once_and_a_line_per_phase() {
    let harness = bes_harness("umbrella-check-phase-lines");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        bes_urls(&err),
        ["https://app.example.com/invocation/inv-42"],
        "{err}"
    );
    assert!(!err.contains("hunter2"), "{err}");
    let lines = phase_lines(&err);
    assert_eq!(
        lines.iter().map(|line| line.0).collect::<Vec<_>>(),
        ["generate", "build", "format", "lint", "typecheck"],
        "{err}"
    );
    let processes = |phase: &str| {
        lines
            .iter()
            .find(|line| line.0 == phase)
            .and_then(|line| line.1.split_once(", "))
            .map(|(_, processes)| processes)
    };
    assert_eq!(
        processes("build"),
        Some("9 processes: 2 disk cache hit, 3 remote cache hit, 4 linux-sandbox"),
        "{err}"
    );
    assert_eq!(processes("format"), None, "{err}");
    let url = err
        .lines()
        .position(|line| bes_urls(line).len() == 1)
        .expect("url");
    let build = err
        .lines()
        .position(|line| {
            phase_lines(line)
                .first()
                .is_some_and(|phase| phase.0 == "build")
        })
        .expect("build");
    assert!(url < build, "{err}");
}

#[test]
fn check_quiet_hides_the_phase_lines_and_the_bes_url() {
    let harness = bes_harness("umbrella-check-phase-quiet");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text", "--quiet"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(phase_lines(&err), [], "{err}");
    assert_eq!(bes_urls(&err), Vec::<&str>::new(), "{err}");
}

#[test]
fn check_without_bes_prints_no_url() {
    let harness = Harness::umbrella_clean("umbrella-check-no-bes");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(bes_urls(&err), Vec::<&str>::new(), "{err}");
    assert_eq!(
        phase_lines(&err)
            .iter()
            .map(|line| line.0)
            .collect::<Vec<_>>(),
        ["generate", "build", "format", "lint", "typecheck"],
        "{err}"
    );
}

#[test]
fn check_json_carries_the_bes_url_and_phase_times() {
    let harness = bes_harness("umbrella-check-phase-json");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(phase_lines(&err), [], "{err}");
    let events = json_events(&out);
    let finished = events.last().expect("last");
    assert_eq!(
        finished["bes_url"], "https://app.example.com/invocation/inv-42",
        "{out}"
    );
    let phases = finished["phases"].as_array().expect("phases");
    let names: Vec<&str> = phases
        .iter()
        .filter_map(|entry| entry["phase"].as_str())
        .collect();
    assert_eq!(
        names,
        ["generate", "build", "format", "lint", "typecheck"],
        "{out}"
    );
    assert!(
        phases.iter().all(|phase| phase["duration_ms"].is_u64()),
        "{out}"
    );
    assert_eq!(phases[1]["processes"]["total"], 9i32, "{out}");
    assert!(phases[2].get("processes").is_none(), "{out}");
}

#[test]
fn check_json_breaks_the_shared_build_down_by_mnemonic() {
    let mut harness = Harness::umbrella_clean("umbrella-check-phase-mnemonics");
    harness.build_metrics = Some(String::from(
        r#"{"id":{"buildMetrics":{}},"buildMetrics":{"timingMetrics":{"criticalPathTime":"1.250s"},"targetMetrics":{"targetsConfigured":"82361"},"actionSummary":{"actionData":[{"mnemonic":"Clippy","actionsExecuted":"2","userTime":"0.300s","systemTime":"0.100s"},{"mnemonic":"Rustc","actionsExecuted":"3","userTime":"2s","systemTime":"0.500s"},{"mnemonic":"CopyFile","actionsExecuted":"0"}]}},"lastMessage":true}"#,
    ));
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let finished = events.last().expect("last");
    let phases = finished["phases"].as_array().expect("phases");
    let build = phases
        .iter()
        .find(|phase| phase["phase"] == "build")
        .expect("build");
    assert_eq!(build["configured_targets"], 82_361i32, "{out}");
    assert_eq!(build["critical_path_ms"], 1250i32, "{out}");
    assert_eq!(
        build["mnemonics"],
        serde_json::json!([
            {"mnemonic": "Rustc", "cpu_ms": 2500i32, "executed": 3i32},
            {"mnemonic": "Clippy", "cpu_ms": 400i32, "executed": 2i32},
        ]),
        "{out}"
    );
    assert!(
        phases
            .iter()
            .filter(|phase| phase["phase"] != "build")
            .all(|phase| phase.get("mnemonics").is_none()
                && phase.get("configured_targets").is_none()),
        "{out}"
    );
}

#[test]
fn check_json_brackets_phase_lifecycles() {
    let harness = Harness::umbrella_clean("umbrella-check-json");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["event"], "command_started");
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(events.last().expect("last")["event"], "command_finished");
    assert_eq!(events.last().expect("last")["exit_code"], 0i32);
    assert_eq!(
        events.last().expect("last")["results_complete"],
        serde_json::json!(true),
        "{out}"
    );
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .all(|notice| notice["code"] != "umbrella_phase_skipped"),
        "{out}"
    );
    assert_eq!(events_of_kind(&events, "command_started").len(), 1);
    assert_eq!(events_of_kind(&events, "command_finished").len(), 1);
    let boundaries: Vec<(&str, &str)> = events
        .iter()
        .filter(|event| event["event"] == "phase_started" || event["event"] == "phase_finished")
        .map(|event| {
            (
                event["event"].as_str().expect("event"),
                event["phase"].as_str().expect("phase"),
            )
        })
        .collect();
    assert_eq!(
        boundaries,
        vec![
            ("phase_started", "generate"),
            ("phase_finished", "generate"),
            ("phase_started", "format"),
            ("phase_finished", "format"),
            ("phase_started", "lint"),
            ("phase_finished", "lint"),
            ("phase_started", "typecheck"),
            ("phase_finished", "typecheck"),
        ]
    );
    for event in &events[1..events.len() - 1] {
        assert_eq!(event["command"], "check", "{event}");
        let phase = event["phase"].as_str().expect("phase");
        assert_eq!(
            event["correlation"],
            serde_json::json!(format!("check/{phase}")),
            "{event}"
        );
        assert_eq!(event["schema"]["major"], dx_output::SCHEMA_MAJOR, "{event}");
    }
}

fn generate_failed_harness(name: &str) -> Harness {
    let mut harness = Harness::umbrella_findings(name);
    harness.bazel_code = 1i32;
    harness.intended = Some(intended_witness_failed(
        "check",
        r#"{"language":"cc","message":"boom"}"#,
    ));
    harness
}

#[test]
fn check_stops_after_generate_failure() {
    let harness = generate_failed_harness("umbrella-generate-failed");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        phase_outcomes(&err),
        ["generate failed, format skipped, lint skipped, typecheck skipped"],
        "{err}"
    );
    assert_eq!(launched_phases(&harness), ["generate"]);
}

#[test]
fn check_json_marks_phases_skipped_after_generate_failure() {
    let harness = generate_failed_harness("umbrella-generate-failed-json");
    let (code, out, _) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let skipped = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
        .count();
    assert_eq!(skipped, 3, "{out}");
}

#[test]
fn check_runs_every_phase_after_ordinary_findings() {
    let harness = Harness::umbrella_findings("umbrella-continue");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        plan_summaries(&out),
        ["generate", ANALYSES[0], ANALYSES[1], ANALYSES[2]].map(|work| (work, "//test:corpus")),
        "{out}"
    );
    assert_eq!(
        phase_outcomes(&err),
        ["generate failed, format findings, lint findings, typecheck findings"],
        "{err}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n",
        "check mode never mutates"
    );
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and the shared build"
    );
}

#[test]
fn check_json_reports_every_phase_after_findings() {
    let harness = Harness::umbrella_findings("umbrella-continue-json");
    let (code, out, _) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(events.last().expect("last")["event"], "command_finished");
    assert_eq!(events.last().expect("last")["exit_code"], 1i32);
    assert_eq!(events_of_kind(&events, "command_started").len(), 1);
    assert_eq!(events_of_kind(&events, "command_finished").len(), 1);
    let started: Vec<&str> = events_of_kind(&events, "phase_started")
        .iter()
        .map(|event| event["phase"].as_str().expect("phase"))
        .collect();
    assert_eq!(started, vec!["generate", "format", "lint", "typecheck"]);
    let format_finished = events_of_kind(&events, "phase_finished")
        .into_iter()
        .find(|event| event["phase"] == "format")
        .expect("format finished");
    assert_eq!(format_finished["exit_code"], 1i32);
    assert_eq!(format_finished["correlation"], "check/format");
    let findings: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_findings")
        .map(|notice| notice["correlation"].as_str().expect("correlation"))
        .collect();
    assert_eq!(
        findings,
        vec!["check/format", "check/lint", "check/typecheck"]
    );
}

#[test]
fn fix_applies_generate_mutation_after_clean_quality() {
    let mut harness = Harness::new("umbrella-fix");
    harness.write_source("src/a.py", "x = 1\n");
    harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    let staged = harness.staged_artifacts();
    let (code, out, err) = fix_apply_with_staged_verify(
        &harness,
        staged,
        Some(intended_witness("check", true, "", "")),
        3,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        generated_files(&out),
        [("Modified", "rust/tests/fixtures/hello/BUILD.bazel")],
        "{out}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert_eq!(
        plan_summaries(&out)
            .into_iter()
            .filter(|(work, _)| *work == "generate")
            .collect::<Vec<_>>(),
        [("generate", "//...")],
        "only quality writes rerun generate: {out}"
    );
    assert_eq!(
        launched_phases(&harness),
        [
            "generate",
            "generate",
            "format",
            "lint+typecheck",
            "generate"
        ],
        "the apply launches, where generate runs until nothing changes, plus one verification launch of generate"
    );
}

#[cfg(unix)]
#[test]
fn check_warns_once_about_an_untracked_file_it_may_not_read_and_carries_on() {
    use std::os::unix::fs::PermissionsExt as _;
    dx_test_scratch::obey_permissions();
    let harness = Harness::umbrella_clean("umbrella-unreadable-untracked");
    let words = ["check", "//...", "--output=json"];
    let (clean, before, _) = harness.run(&words);
    harness.write_source("left.yaml", "kind: Pod\n");
    let left = harness.workspace.join("left.yaml");
    fs::set_permissions(&left, fs::Permissions::from_mode(0o000)).expect("chmod");
    let (code, out, err) = harness.run(&words);
    let kinds = |text: &str| -> Vec<String> {
        json_events(text)
            .iter()
            .filter(|event| event["code"] != "unreadable_file")
            .map(|event| event["event"].to_string())
            .collect()
    };
    assert_eq!((code, kinds(&out)), (clean, kinds(&before)), "{out}{err}");
    let events = json_events(&out);
    let named: Vec<&Value> = events_of_kind(&events, "notice")
        .into_iter()
        .filter(|notice| notice["code"] == "unreadable_file")
        .map(|notice| &notice["path"])
        .collect();
    let warned = stderr_diagnostics(&err)
        .iter()
        .filter(|(warning, _)| *warning == "unreadable_file")
        .count();
    assert_eq!(named, ["left.yaml"], "{out}");
    assert_eq!(warned, 1, "{err}");
}

#[test]
fn check_without_a_scope_runs_every_test() {
    for scope in [&[][..], &["//..."]] {
        let harness = Harness::umbrella_clean("umbrella-default-scope-tests");
        let mut words = vec!["check", "--output=text"];
        words.extend(scope);
        let (_, out, err) = harness.run(&words);
        assert_eq!(
            plan_summaries(&out),
            ["generate", ANALYSES[0], ANALYSES[1], ANALYSES[2], "test"].map(|work| (work, "//...")),
            "{scope:?}: {out}{err}"
        );
        assert!(
            harness
                .build_argv
                .borrow()
                .iter()
                .any(|argv| ["test", "//..."]
                    .iter()
                    .all(|word| argv.iter().any(|arg| arg == word))),
            "{scope:?}: {out}{err}"
        );
    }
}

#[test]
fn check_runs_the_test_phase_only_where_a_test_rule_exists() {
    for (class, tested) in [("rust_library", false), ("rust_test", true)] {
        let harness = Harness::umbrella_clean("umbrella-testless");
        let rule =
            serde_json::json!({"type": "RULE", "rule": {"name": "//app:it", "ruleClass": class}});
        harness
            .query
            .rules
            .borrow_mut()
            .extend(format!("\n{rule}\n").into_bytes());
        harness.query.script_info("64000MB\n");
        harness.query.stand_targets(Some("//app:it\n"));
        let (code, out, err) = harness.run(&["check", "--output=text"]);
        let launched = harness
            .build_argv
            .borrow()
            .iter()
            .any(|argv| argv.iter().any(|arg| arg == "test"));
        assert_eq!(launched, tested, "{class}: {code} {out}{err}");
        assert_eq!(
            err.contains("the workspace has no test targets"),
            !tested,
            "{class}: {err}"
        );
    }
}

#[test]
fn a_file_that_no_target_checks_fails_check_only_in_an_adopted_workspace() {
    const ADOPTED: &str = "load(\"@rules_dx//core:defs.bzl\", \"yaml_library\")\n";
    const FAILS: &str = "no target checks";
    const UNSURE: &str = "a package does not load, so dx cannot tell whether a target checks";
    let rows = [
        (ADOPTED, 0i32, FAILS, 1i32),
        ("", 0i32, FAILS, 0i32),
        (ADOPTED, 3i32, UNSURE, 0i32),
    ];
    for (row, (root_build, loaded, problem, want)) in rows.into_iter().enumerate() {
        for output in ["text", "json"] {
            let harness = Harness::umbrella_clean(&format!("unplaced-{row}-{output}"));
            harness.write_source("BUILD.bazel", root_build);
            harness.write_source("test/a.rs", "");
            harness.write_source("test/a.yaml", "a: 1\n");
            harness.write_source("test/key.asc", "-----BEGIN PGP PUBLIC KEY BLOCK-----\n");
            harness.write_source("test/BUILD.bazel", "");
            harness.query.stand_sources(loaded, &["//test:corpus"]);
            let format = format!("--output={output}");
            let (code, out, err) = harness.run(&["check", "//test/...", &format]);
            assert_eq!(code, want, "{root_build:?}: {out}{err}");
            if output == "json" {
                let events = json_events(&out);
                let notices: Vec<&Value> = events_of_kind(&events, "notice")
                    .into_iter()
                    .filter(|event| event["code"] == "files_unchecked")
                    .collect();
                assert_eq!(notices.len(), 1, "{out}{err}");
                assert_eq!(
                    notices[0]["scope"],
                    serde_json::json!(["test/BUILD.bazel", "test/a.rs", "test/a.yaml"])
                );
            } else {
                for file in ["test/a.rs", "test/a.yaml"] {
                    assert_eq!(
                        err.matches(&format!("dx: files_unchecked: {problem} {file}\n"))
                            .count(),
                        1,
                        "{err}"
                    );
                }
                assert_eq!(
                    err.contains("next: run `dx generate --apply`"),
                    problem == FAILS,
                    "{err}"
                );
            }
        }
    }
}

#[test]
fn a_target_that_uses_unchecked_files_gets_one_line() {
    for (used, named, want) in [
        (&["a.rs"][..], "test/a.rs", 0i32),
        (
            &["a.rs", "b.rs", "c.rs"],
            "test/a.rs test/b.rs test/c.rs",
            0,
        ),
        (
            &["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"],
            "test/a.rs test/b.rs test/c.rs and 2 more",
            0,
        ),
        (&["a.rs", "z.json"], "test/z.json test/a.rs", 1),
        (
            &["a.json", "b.xml", "c.html", "d.md"],
            "test/a.json test/b.xml test/c.html and 1 more",
            1,
        ),
    ] {
        for output in ["text", "json"] {
            let harness =
                Harness::umbrella_clean(&format!("unsourced-{}-{}-{output}", used.len(), used[0]));
            harness.write_source(
                "BUILD.bazel",
                "load(\"@rules_dx//core:defs.bzl\", \"yaml_library\")\n",
            );
            for file in used {
                harness.write_source(&format!("test/{file}"), "");
            }
            harness
                .query
                .stand_sources(0, &["//test:corpus", "//:BUILD.bazel"]);
            let upstream = "//test:corpus_upstream";
            let mut records: Vec<Value> = String::from_utf8_lossy(&harness.query.rules.borrow())
                .lines()
                .map(|line| serde_json::from_str(line).expect("record"))
                .collect();
            for record in &mut records {
                if record["rule"]["name"] == "//test:corpus" {
                    record["rule"]["attribute"]
                        .as_array_mut()
                        .expect("attributes")
                        .push(serde_json::json!({"name": "upstream", "type": "LABEL", "stringValue": upstream}));
                }
            }
            let inputs: Vec<String> = used.iter().map(|file| format!("//test:{file}")).collect();
            records.push(serde_json::json!({"type": "RULE", "rule": {
                "name": upstream,
                "ruleClass": "go_library",
                "ruleInput": inputs,
                "attribute": [{"name": "tags", "type": "STRING_LIST", "stringListValue": ["manual"]}],
            }}));
            let lines: Vec<String> = records.iter().map(ToString::to_string).collect();
            *harness.query.rules.borrow_mut() = lines.join("\n").into_bytes();
            let (code, out, err) =
                harness.run(&["check", "//test/...", &format!("--output={output}")]);
            assert_eq!(code, want, "{out}{err}");
            let message = format!("//test:corpus uses files that no target checks: {named}");
            if output == "json" {
                let events = json_events(&out);
                let notices: Vec<&Value> = events_of_kind(&events, "notice")
                    .into_iter()
                    .filter(|event| event["code"] == "files_unchecked")
                    .collect();
                assert_eq!(notices.len(), 1, "{out}{err}");
                assert_eq!(notices[0]["labels"], serde_json::json!(["//test:corpus"]));
                assert_eq!(
                    notices[0]["scope"].as_array().map(Vec::len),
                    Some(used.len())
                );
            } else {
                assert_eq!(err.matches("files_unchecked").count(), 1, "{err}");
                assert!(
                    err.contains(&format!("dx: files_unchecked: {message}\n")),
                    "{err}"
                );
            }
        }
    }
}
