use super::super::PhaseCollector;
use super::support::merged_runs;
use super::support::staged_runner;
use super::support::start_from_commit;
use super::support::start_from_empty_commit;
use super::support::umbrella_invocation;
use crate::test_support::Harness;
use alloc::collections::BTreeMap;
use dx_cli_testing::event_codes;
use dx_cli_testing::events_of_kind;
use dx_cli_testing::json_events;
use dx_exec_core::common::PhaseKind;
use dx_plan::args::Command;
use dx_plan::args::Invocation;
use dx_plan::reports;
use dx_process::ChildStatus;
use dx_process::Runner;
use dx_test_scratch::dx_module;
use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;

const COMMITS_ON: &str = "dx.settings(commits = \"conventional\")";

const PATCHED_MODULE: &str = "single_version_override(\n    module_name = \"m\",\n    patch_strip = 1,\n    patches = [\"//patches/m:a.patch\"],\n    version = \"1.0.0\",\n)\n";

struct Upstream<R> {
    code: i32,
    inner: R,
    json: &'static str,
}

impl<R: Runner> Runner for Upstream<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        match argv.iter().skip_while(|arg| *arg != "--released").nth(1) {
            Some(file) => {
                fs::write(file, self.json)?;
                Ok(ChildStatus::exited(self.code))
            }
            None => self.inner.run(argv, cwd, env),
        }
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

fn check_with_failing_lint(name: &str, words: &[&str]) -> (Harness, i32, String, String) {
    let harness = Harness::umbrella_clean(name);
    let (artifact, _) = harness
        .staged_artifacts()
        .into_iter()
        .next()
        .expect("artifact");
    let findings = harness.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![harness.replacement(b"y")],
    );
    let staged = staged_runner(
        &harness,
        vec![(artifact, findings)],
        harness.intended.clone(),
        1,
    );
    let inv = umbrella_invocation(&harness, words);
    let (code, out, err) = harness.execute_with(&inv, &staged);
    (harness, code, out, err)
}

fn script_base(harness: &Harness, base: &str) {
    harness.query.script_checkout_git(0, "true\n");
    harness.query.script_git(0, "origin/main\n");
    harness.query.script_git(0, &format!("{base}\n"));
    harness.query.script_git(0, &format!("{base}\n"));
}

fn commits_harness(name: &str, tags: &str, subject: &str) -> (Harness, Invocation) {
    let harness = Harness::umbrella_clean(name);
    let root = harness.workspace.clone();
    let git = |args: &[&str]| dx_test_git::git_ok(&root, &root, args);
    let base = start_from_empty_commit(&harness);
    harness.write_source("MODULE.bazel", &dx_module(tags));
    drop(git(&["add", "MODULE.bazel"]));
    drop(git(&["commit", "-q", "-m", subject]));
    script_base(&harness, &base);
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=text"]);
    (harness, inv)
}

#[test]
fn check_reports_a_commit_that_is_not_conventional() {
    let (harness, inv) = commits_harness("umbrella-commits-bad", COMMITS_ON, "update stuff");
    harness.write_source("test/BUILD.bazel", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("update stuff: not a conventional commit"),
        "{err}"
    );
}

#[test]
fn check_accepts_conventional_commits() {
    let (harness, inv) = commits_harness("umbrella-commits-good", COMMITS_ON, "fix: update stuff");
    harness.write_source("test/BUILD.bazel", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("conventional"), "{err}");
}

#[test]
fn check_skips_the_commits_phase_without_the_key() {
    let (harness, inv) = commits_harness("umbrella-commits-off", "", "update stuff");
    harness.write_source("test/BUILD.bazel", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("conventional"), "{err}");
}

fn unscripted_base_harness(name: &str, tags: &str) -> (Harness, Invocation) {
    let harness = Harness::umbrella_clean(name);
    let _base = start_from_empty_commit(&harness);
    harness.write_source("MODULE.bazel", &dx_module(tags));
    harness.write_source("test/BUILD.bazel", "");
    harness.query.script_checkout_git(0, "true\n");
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=text"]);
    (harness, inv)
}

fn script_no_default_branch(harness: &Harness) {
    for _ in 0..5i32 {
        harness.query.script_git(1, "");
    }
}

#[test]
fn check_fails_when_a_shallow_clone_hides_the_base() {
    let (harness, inv) = unscripted_base_harness("umbrella-commits-shallow", COMMITS_ON);
    script_no_default_branch(&harness);
    harness.write_source(".git/shallow", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("dx: commits_unavailable: commits: git history is shallow"),
        "{err}"
    );
}

#[test]
fn check_skips_commits_without_a_default_branch() {
    let (harness, inv) = unscripted_base_harness("umbrella-commits-no-base", COMMITS_ON);
    script_no_default_branch(&harness);
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("commits"), "{err}");
}

#[test]
fn check_reports_a_commit_range_git_cannot_read() {
    let (harness, inv) = commits_harness("umbrella-commits-unread", COMMITS_ON, "fix: ok");
    let root = harness.workspace.clone();
    drop(dx_test_git::git_ok(
        &root,
        &root,
        &["config", "log.date", "no-such-format"],
    ));
    harness.write_source("test/BUILD.bazel", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("dx: commits_unavailable: commits: cannot read the commits in"),
        "{err}"
    );
}

#[test]
fn json_check_says_when_committed_build_output_was_not_checked() {
    let (harness, _) = unscripted_base_harness("umbrella-unchecked-json", "");
    script_no_default_branch(&harness);
    let root = harness.workspace.clone();
    let git = |args: &[&str]| dx_test_git::git_ok(&root, &root, args);
    drop(git(&["add", "test/BUILD.bazel"]));
    drop(git(&["commit", "-q", "-m", "fix: add build"]));
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        events_of_kind(&json_events(&out), "notice")
            .iter()
            .any(|event| event["code"] == "files_unchecked"),
        "{out}"
    );
}

fn patches_harness(name: &str, version: &str, output: &str) -> (Harness, Invocation) {
    let harness = Harness::umbrella_clean(name);
    let root = harness.workspace.clone();
    let git = |args: &[&str]| dx_test_git::git_ok(&root, &root, args);
    let base = start_from_commit(
        &harness,
        "dx-exec-check-test-patched-commit-",
        &[
            ("MODULE.bazel", PATCHED_MODULE),
            ("patches/upstream.py", ""),
        ],
    );
    harness.write_source("MODULE.bazel", &PATCHED_MODULE.replace("1.0.0", version));
    drop(git(&["commit", "-q", "-am", "bump m"]));
    harness.query.script_git(0, "");
    harness.query.script_git(0, "");
    script_base(&harness, &base);
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", output]);
    harness.write_source("test/BUILD.bazel", "");
    (harness, inv)
}

#[test]
fn check_flags_a_patch_whose_fix_is_in_the_bumped_version() {
    let released = "{\"patches/m/a.patch\": [\"v1.1.0\"]}";
    let (harness, inv) = patches_harness("umbrella-patch-released", "1.1.0", "--output=text");
    let runner = Upstream {
        inner: harness.runner(),
        json: released,
        code: 0,
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("dx: warning: patches: patches/m/a.patch: the upstream fix is in m 1.1.0; delete the patch\n"),
        "{err}"
    );
    let (harness_3, inv_3) = patches_harness("umbrella-patch-json", "1.1.0", "--output=json");
    let runner_3 = Upstream {
        inner: harness_3.runner(),
        json: released,
        code: 0,
    };
    let (code_3, out_3, err_3) = harness_3.execute_with(&inv_3, &runner_3);
    assert_eq!(code_3, 1i32, "{out_3}{err_3}");
    assert!(
        event_codes(&json_events(&out_3)).contains(&"patch_upstream_released"),
        "{out_3}"
    );
    let (harness_2, inv_2) = patches_harness("umbrella-patch-kept", "1.0.5", "--output=text");
    let runner_2 = Upstream {
        inner: harness_2.runner(),
        json: released,
        code: 0,
    };
    let (code_2, out_2, err_2) = harness_2.execute_with(&inv_2, &runner_2);
    assert_eq!(code_2, 0i32, "{out_2}{err_2}");
    assert!(!err_2.contains("patches:"), "{err_2}");
}

#[test]
fn check_warns_when_the_upstream_check_cannot_run() {
    let (harness, inv) = patches_harness("umbrella-patch-broken", "1.1.0", "--output=text");
    let runner = Upstream {
        inner: harness.runner(),
        json: "",
        code: 2,
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        err.contains(
            "dx: warning: patches: cannot check upstream fixes: //patches:upstream exited 2\n"
        ),
        "{err}"
    );
}

#[test]
fn check_target_hints_name_dx_check_apply_with_the_user_patterns() {
    let harness = Harness::umbrella_findings("umbrella-target-hint");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("file(s) need changes. Apply them with: dx check --apply //test:corpus\n"),
        "{err}"
    );
    assert!(!err.contains("dx format --apply"), "{err}");
    assert!(
        err.ends_with(
            "next: to fix the files that need changes, run: dx check --apply //test:corpus\n"
        ),
        "{err}"
    );
}

#[test]
fn check_findings_phases_keep_their_findings_in_a_complete_report() {
    let (harness, code, out, err) = check_with_failing_lint(
        "umbrella-failed-lint",
        &[
            "check",
            "//test:corpus",
            "--output=json",
            "--report=sarif=out.sarif",
        ],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let report = *events_of_kind(&events, "report")
        .last()
        .expect("umbrella report");
    assert_eq!(report["results_complete"], serde_json::json!(true));
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(true));
    let runs = merged_runs(&harness);
    assert_eq!(runs.len(), 2, "lint and typecheck captures are retained");
    assert!(
        runs[0]["results"]
            .as_array()
            .is_some_and(|results| !results.is_empty()),
        "{runs:?}"
    );
    let skipped: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
        .map(|notice| notice["correlation"].as_str().expect("correlation"))
        .collect();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(
        events_of_kind(&events, "error").is_empty(),
        "a findings failure is not a collection failure: {out}"
    );
}

#[test]
fn check_failed_phase_with_a_failed_report_write_keeps_its_exit() {
    let (_, code, out, err) = check_with_failing_lint(
        "umbrella-failed-lint-write",
        &[
            "check",
            "//test:corpus",
            "--output=text",
            "--report=sarif=missing-dir/out.sarif",
        ],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("report_failed"), "{err}");
}

#[test]
fn collector_keeps_what_a_failed_phase_wrote() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-umbrella-collector-failed-");
    let good = dir.path().join("good.sarif");
    let bad = dir.path().join("bad.sarif");
    let missing = dir.path().join("missing.sarif");
    fs::write(
        &good,
        reports::render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), true)
            .expect("render"),
    )
    .expect("good capture");
    fs::write(&bad, b"{").expect("bad capture");
    for (path, expected) in [
        (&good, Vec::new()),
        (&bad, vec![("lint", "sarif capture is malformed")]),
        (&missing, Vec::new()),
    ] {
        let mut collector = PhaseCollector::default();
        collector.plan(Command::Lint, "lint");
        collector.require_capture(0, path.clone());
        collector.record_exit(0, 1, PhaseKind::Tool);
        collector.collect();
        assert_eq!(collector.collection_failures(), expected);
        assert!(!collector.complete());
        let document: Value = serde_json::from_str(&collector.document()).expect("JSON");
        assert_eq!(
            document["runs"].as_array().expect("runs").len(),
            usize::from(path == &good)
        );
    }
}
