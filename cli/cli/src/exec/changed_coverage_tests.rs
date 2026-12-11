use super::test_support::*;
use dx_exec_test_reports::changed_lines;
use dx_plan::args::AffectedHandoff;
use dx_plan::args::Invocation;
use dx_plan::resolve::base;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_testing::CommandExt as _;
use dx_testing::cli;
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
use std::io;
use std::path::Path;
use std::process::Command;

const SOURCES_ASPECT: &str = "//core/quality:coverage_sources.bzl%dx_coverage_sources_aspect";
const OWNS_A: &str = "v2 cell linux_x86_64\nprod source src/a.py\n";
const HALF_LCOV: &str = "SF:src/a.py\nDA:1,1\nDA:2,0\nend_of_record\n";

struct RealGit;

impl QueryRunner for RealGit {
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.run_query(argv, cwd)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let output = Command::new(&argv[0])
            .args(&argv[1..])
            .current_dir(cwd)
            .run_output()?;
        Ok(QueryResult {
            code: output.status.code(),
            stderr: output.stderr,
            stdout: output.stdout,
        })
    }
}

fn gate_harness(name: &str, manifest: &str, lcov: &str) -> Harness {
    let harness = Harness::new(name);
    write_manifest_sources(&harness, manifest);
    let lcov_uri = write_bep_artifact(&harness, "coverage.dat", lcov.as_bytes());
    let manifest_uri = write_bep_artifact(&harness, "sources.txt", manifest.as_bytes());
    let set = serde_json::json!({
        "id": {"namedSet": {"id": "s1"}},
        "namedSetOfFiles": {"files": [{"name": "lib.dx_coverage_sources.txt", "uri": manifest_uri}]},
    })
    .to_string();
    let completed = serde_json::json!({
        "id": {"targetCompleted": {"label": "//a:lib", "aspect": SOURCES_ASPECT}},
        "completed": {
            "success": true,
            "outputGroup": [{"name": "dx_coverage_sources", "fileSets": [{"id": "s1"}]}],
        },
    })
    .to_string();
    Harness {
        raw_bep: Some(vec![
            set,
            completed,
            test_result_line("//a:t", &[(String::from("test.lcov"), lcov_uri)]),
        ]),
        ..harness
    }
}

fn script_changes(harness: &Harness, diff: &str, untracked: &str) {
    harness.query.script_git(0, "origin/main\n");
    harness.query.script_git(0, "def456\n");
    harness.query.script_git(0, "abc123\n");
    harness.query.script_git(0, diff);
    harness.query.script_git(0, untracked);
}

fn diff_adding(path: &str, start: u32, count: u32) -> String {
    let body = "+x\n".repeat(usize::try_from(count).expect("count fits usize"));
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -0,0 +{start},{count} @@\n{body}"
    )
}

fn gate_event(out: &str) -> serde_json::Value {
    let events = json_events(out);
    let gates: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| event["event"] == "changed_line_coverage")
        .collect();
    assert_eq!(gates.len(), 1, "{out}");
    gates[0].clone()
}

fn has_error(out: &str, code: &str) -> bool {
    json_events(out)
        .iter()
        .any(|event| event["event"] == "error" && event["code"] == code)
}

#[test]
fn covered_changed_lines_pass() {
    let harness = gate_harness("changed-pass", OWNS_A, HALF_LCOV);
    script_changes(&harness, &diff_adding("src/a.py", 1, 1), "");
    coverage_minimums(&harness, "min_changed_lines = 80");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains(
            "dx: changed-line coverage 100.00% (1/1 lines) meets minimum 80% against merge-base abc123"
        ),
        "{err}"
    );
    let calls = harness.query.git_calls.borrow();
    let diff = calls
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == "-U0"))
        .expect("diff call");
    assert!(diff.iter().any(|arg| arg == "--relative"), "{diff:?}");
    assert_eq!(diff.last().map(String::as_str), Some("abc123"));
}

#[test]
fn covered_changed_lines_pass_in_json() {
    let harness = gate_harness("changed-pass-json", OWNS_A, HALF_LCOV);
    script_changes(&harness, &diff_adding("src/a.py", 1, 1), "");
    coverage_minimums(&harness, "min_changed_lines = 80");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let event = gate_event(&out);
    assert_eq!(event["result"], "pass", "{event}");
    assert_eq!(event["base"], "origin/main", "{event}");
    assert_eq!(event["merge_base"], "abc123", "{event}");
    assert_eq!(event["minimum"], 80i32, "{event}");
    assert_eq!(event["covered_lines"], 1i32, "{event}");
    assert_eq!(event["eligible_lines"], 1i32, "{event}");
    assert_eq!(event["dx_version"], dx_adopt::DX_VERSION, "{event}");
}

#[test]
fn uncovered_changed_lines_fail_with_locations() {
    let harness = gate_harness("changed-fail", OWNS_A, HALF_LCOV);
    script_changes(&harness, &diff_adding("src/a.py", 1, 2), "");
    coverage_minimums(&harness, "min_changed_lines = 80");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: changed-line coverage 50.00% (1/2 lines) below minimum 80% against merge-base abc123 (changed_line_coverage_below_minimum)"),
        "{err}"
    );
    assert!(
        err.contains("dx: changed_line_uncovered: src/a.py:2"),
        "{err}"
    );
}

#[test]
fn uncovered_changed_lines_fail_in_json() {
    let harness = gate_harness("changed-fail-json", OWNS_A, HALF_LCOV);
    script_changes(&harness, &diff_adding("src/a.py", 1, 2), "");
    coverage_minimums(&harness, "min_changed_lines = 80");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let event = gate_event(&out);
    assert_eq!(event["result"], "fail", "{event}");
    assert_eq!(
        event["uncovered"],
        serde_json::json!([{"path": "src/a.py", "line": 2i32}])
    );
    assert!(
        has_error(&out, "changed_line_coverage_below_minimum"),
        "{out}"
    );
}

#[test]
fn no_changed_executable_lines_is_not_applicable() {
    let harness = gate_harness("changed-none", OWNS_A, HALF_LCOV);
    script_changes(&harness, &diff_adding("README.md", 1, 3), "");
    coverage_minimums(&harness, "min_changed_lines = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains("dx: changed-line coverage not applicable: no changed executable lines against merge-base abc123"),
        "{err}"
    );
}

#[test]
fn no_changed_executable_lines_is_not_applicable_in_json() {
    let harness = gate_harness("changed-none-json", OWNS_A, HALF_LCOV);
    script_changes(&harness, "", "");
    coverage_minimums(&harness, "min_changed_lines = 100");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(gate_event(&out)["result"], "not-applicable");
    assert!(!out.contains("changed_line_coverage_"), "{out}");
}

#[test]
fn changed_file_missing_from_report_is_incomplete() {
    let harness = gate_harness(
        "changed-missing",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        HALF_LCOV,
    );
    harness.write_source("src/b.py", "b = 1\n");
    script_changes(&harness, &diff_adding("src/b.py", 1, 1), "");
    coverage_minimums(&harness, "min_changed_lines = 0");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: changed sources absent from the coverage report against merge-base abc123: src/b.py (changed_line_coverage_incomplete)"),
        "{err}"
    );
}

#[test]
fn changed_file_missing_from_report_is_incomplete_in_json() {
    let harness = gate_harness(
        "changed-missing-json",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        HALF_LCOV,
    );
    harness.write_source("src/b.py", "b = 1\n");
    script_changes(&harness, "", "src/b.py\0.dx/state\0");
    coverage_minimums(&harness, "min_changed_lines = 0");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let event = gate_event(&out);
    assert_eq!(event["result"], "incomplete", "{event}");
    assert_eq!(event["uninstrumented"], serde_json::json!(["src/b.py"]));
    assert!(has_error(&out, "changed_line_coverage_incomplete"), "{out}");
}

#[test]
fn untracked_source_counts_every_line() {
    let harness = gate_harness(
        "changed-untracked",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/n.py\n",
        "SF:src/a.py\nDA:1,1\nend_of_record\nSF:src/n.py\nDA:1,1\nDA:2,0\nend_of_record\n",
    );
    harness.write_source("src/n.py", "a = 1\nb = 2\n");
    script_changes(&harness, "", "src/n.py\0");
    coverage_minimums(&harness, "min_changed_lines = 60");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("(1/2 lines) below minimum 60%"), "{err}");
    assert!(err.contains("changed_line_uncovered: src/n.py:2"), "{err}");
}

#[test]
fn missing_default_branch_is_unavailable() {
    let harness = gate_harness("changed-no-branch", OWNS_A, HALF_LCOV);
    coverage_minimums(&harness, "min_changed_lines = 80");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(gate_event(&out)["result"], "unavailable");
    assert!(
        has_error(&out, "changed_line_coverage_unavailable"),
        "{out}"
    );
    assert!(out.contains("cannot find the default branch"), "{out}");
}

#[test]
fn shallow_clone_merge_base_failure_is_unavailable() {
    let harness = gate_harness("changed-shallow", OWNS_A, HALF_LCOV);
    harness.write_source(".git/shallow", "abc\n");
    harness.query.script_git(0, "origin/main\n");
    harness.query.script_git(0, "def456\n");
    harness.query.script_git(128, "");
    coverage_minimums(&harness, "min_changed_lines = 80");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("dx: git history is shallow"), "{err}");
}

#[test]
fn diff_failure_is_unavailable() {
    let harness = gate_harness("changed-diff-fails", OWNS_A, HALF_LCOV);
    harness.query.script_git(0, "origin/main\n");
    harness.query.script_git(0, "def456\n");
    harness.query.script_git(0, "abc123\n");
    harness.query.script_git(1, "");
    coverage_minimums(&harness, "min_changed_lines = 80");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("dx: git diff failed"), "{err}");
}

#[test]
fn changed_line_minimum_comes_from_dx_toml() {
    let harness = gate_harness("changed-config", OWNS_A, HALF_LCOV);
    harness.write_source(
        "dx.toml",
        "schema_version = 1\n[coverage]\nmin_changed_lines = 100\n",
    );
    script_changes(&harness, &diff_adding("src/a.py", 2, 1), "");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(gate_event(&out)["result"], "fail");
}

fn run_phase(harness: &Harness, base: impl Fn(&mut Invocation)) -> (i32, String) {
    let mut phase = dx_plan::args::apply_here(
        &invocation(&["coverage", "--output=json"]),
        &harness.workspace,
        &harness.cwd,
    )
    .expect("resolve workspace");
    coverage_minimums(harness, "min_changed_lines = 80");
    base(&mut phase);
    let runner = harness.runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let (code, _, _) =
        super::workflow::execute_workflow_phase(&phase, harness.env(&runner, &mut out, &mut err));
    (code, String::from_utf8(out).expect("stdout"))
}

#[test]
fn check_coverage_phase_applies_the_dx_toml_minimum() {
    let harness_101 = gate_harness("cov-threshold-config-check", OWNS_A, HALF_LCOV);
    harness_101.write_source("dx.toml", "schema_version = 1\n[coverage]\nmin = 80\n");
    let mut check = dx_plan::args::apply_here(
        &invocation(&["check", "--affected", "--coverage", "--output=text"]),
        &harness_101.workspace,
        &harness_101.cwd,
    )
    .expect("resolve workspace");
    check.affected_handoff = Some(AffectedHandoff {
        coverage_tests: vec!["//a:t".to_owned()],
        ..AffectedHandoff::default()
    });
    let phase = check
        .umbrella_request()
        .expect("umbrella")
        .coverage
        .expect("coverage phase");
    let runner = harness_101.runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let (code, _, _) = super::workflow::execute_workflow_phase(
        &phase,
        harness_101.env(&runner, &mut out, &mut err),
    );
    let err_2 = String::from_utf8(err).expect("stderr");
    assert_eq!(code, 1i32, "{err_2}");
    assert!(err_2.contains("coverage_below_minimum"), "{err_2}");
}

#[test]
fn changed_lines_compare_against_the_base_flag() {
    let harness = gate_harness("changed-base-flag", OWNS_A, HALF_LCOV);
    harness.query.script_git(0, "def456\n");
    harness.query.script_git(0, "abc123\n");
    harness.query.script_git(0, &diff_adding("src/a.py", 1, 1));
    harness.query.script_git(0, "");
    let (code, out) = run_phase(&harness, |phase| {
        phase.base = Some("origin/release".to_owned());
    });
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(gate_event(&out)["base"], "origin/release");
    let calls = harness.query.git_calls.borrow();
    let merge_base = calls
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == "merge-base"))
        .expect("merge-base call");
    assert!(
        merge_base.iter().any(|arg| arg == "origin/release"),
        "{merge_base:?}"
    );
}

#[test]
fn changed_lines_compare_against_the_since_commit() {
    let harness = gate_harness("changed-since", OWNS_A, HALF_LCOV);
    harness.query.script_checkout_git(128, "");
    harness.query.script_checkout_git(128, "");
    harness.query.script_checkout_git(0, "true\n");
    harness.query.script_git(0, "abc123\n");
    harness.query.script_git(0, &diff_adding("src/a.py", 1, 1));
    harness.query.script_git(0, "");
    let (code, out) = run_phase(&harness, |phase| {
        phase.since = Some("HEAD~3".to_owned());
    });
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(gate_event(&out)["base"], "HEAD~3");
    let calls = harness.query.git_calls.borrow();
    assert!(
        !calls
            .iter()
            .any(|argv| argv.iter().any(|arg| arg == "merge-base")),
        "{calls:?}"
    );
    let diff = calls
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == "-U0"))
        .expect("diff call");
    assert_eq!(diff.last().map(String::as_str), Some("abc123"));
}

#[test]
fn without_the_flag_dx_runs_no_git() {
    let harness = gate_harness("changed-absent", OWNS_A, HALF_LCOV);
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    assert!(harness.query.git_calls.borrow().is_empty());
    assert!(!out.contains("changed_line_coverage"), "{out}");
}

#[test]
fn real_git_counts_renames_untracked_files_and_a_nested_workspace() {
    let repo = dx_test_scratch::scratch("dx-exec-test-changed-real-git-").unwrap();
    let root = repo.path();
    let git = |args: &[&str]| dx_test_scratch::git(root, root, args).unwrap();
    let write = |path: &str, text: &str| {
        let full = root.join(path);
        fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
        fs::write(full, text).expect("write");
    };
    let body: String = (1i32..=20i32)
        .map(|n| format!("line_{n} = {n}\n"))
        .collect::<Vec<_>>()
        .concat();
    write("ws/src/old.py", &body);
    write("ws/src/keep.py", "a = 1\n");
    write("outside.py", "a = 1\n");
    drop(git(&["init", "--quiet", "--initial-branch=main"]));
    drop(git(&["add", "."]));
    drop(git(&["commit", "--quiet", "-m", "base"]));
    drop(git(&["checkout", "--quiet", "-b", "topic"]));
    drop(git(&["mv", "ws/src/old.py", "ws/src/new.py"]));
    write("ws/src/new.py", &body.replace("line_3 = 3", "line_3 = 33"));
    write("outside.py", "a = 2\n");
    drop(git(&["commit", "--quiet", "-am", "rename"]));
    write("ws/src/my file.py", "x = 1\ny = 2\n");
    write("ws/.dx/local/state.txt", "ignored\n");
    let workspace = root.join("ws");
    let (branch, base) =
        base::named_base(&workspace, &RealGit, None).unwrap_or_else(|_| panic!("merge-base"));
    assert_eq!(branch, "main");
    let added = changed_lines(&workspace, &RealGit, &base).expect("changed lines");
    let keys: Vec<&str> = added.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["src/my file.py", "src/new.py"], "{added:?}");
    assert_eq!(added["src/new.py"], std::iter::once(3).collect());
    assert_eq!(added["src/my file.py"], [1, 2].into_iter().collect());
}

#[test]
fn real_git_keys_modified_files_under_diff_prefix_config() {
    for key in ["diff.mnemonicPrefix", "diff.noprefix"] {
        let repo = dx_test_scratch::scratch("dx-exec-test-changed-prefix-config-").unwrap();
        let root = repo.path();
        fs::create_dir_all(root.join("pkg")).expect("mkdir");
        fs::write(root.join("pkg/A.rs"), "a\nb\n").expect("write");
        drop(
            dx_test_scratch::git(root, root, &["init", "--quiet", "--initial-branch=main"])
                .unwrap(),
        );
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "base"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["config", key, "true"]).unwrap());
        fs::write(root.join("pkg/A.rs"), "a\nb\nc\n").expect("write");
        let added = changed_lines(root, &RealGit, "HEAD").expect("changed lines");
        assert_eq!(added["pkg/A.rs"], std::iter::once(3).collect(), "{key}");
    }
}

#[test]
fn bare_test_runs_everything_without_git() {
    let harness = Harness::new("bare-no-git");
    let words = cli::strings(&["test", "--output=text"]);
    let inv = dx_plan::args::parse(&words).expect("parse");
    let (_, _, err) = harness.execute_with(&inv, &harness.runner());
    assert!(harness.query.git_calls.borrow().is_empty());
    assert!(!err.contains("dx: scope:"), "{err}");
    assert!(!err.contains("dx: affected:"), "{err}");
}

#[test]
fn explicit_affected_without_git_exits_2() {
    let harness = Harness::new("explicit-no-git");
    let words = cli::strings(&["test", "--affected", "--output=text"]);
    let inv = dx_plan::args::parse(&words).expect("parse");
    let (code, _, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 2i32, "{err}");
}

#[test]
fn untracked_non_utf8_source_counts_every_line() {
    let harness = gate_harness(
        "changed-latin1",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/n.py\n",
        "SF:src/a.py\nDA:1,1\nend_of_record\nSF:src/n.py\nDA:1,1\nDA:2,0\nend_of_record\n",
    );
    let full = harness.workspace.join("src/n.py");
    fs::create_dir_all(full.parent().expect("parent")).expect("parent dir");
    fs::write(&full, b"a = 1\nb = '\xe9'\n").expect("latin-1 source");
    script_changes(&harness, "", "src/n.py\0");
    coverage_minimums(&harness, "min_changed_lines = 60");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("(1/2 lines) below minimum 60%"), "{err}");
    assert!(err.contains("changed_line_uncovered: src/n.py:2"), "{err}");
}

#[cfg(unix)]
#[test]
fn unreadable_untracked_source_is_unavailable() {
    use std::os::unix::fs::PermissionsExt as _;
    let harness = gate_harness(
        "changed-unreadable",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/n.py\n",
        "SF:src/a.py\nDA:1,1\nend_of_record\nSF:src/n.py\nDA:1,1\nend_of_record\n",
    );
    harness.write_source("src/n.py", "a = 1\n");
    let full = harness.workspace.join("src/n.py");
    fs::set_permissions(&full, Permissions::from_mode(0o000)).expect("chmod");
    if fs::read(&full).is_ok() {
        return;
    }
    script_changes(&harness, "", "src/n.py\0");
    coverage_minimums(&harness, "min_changed_lines = 60");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(gate_event(&out)["result"], "unavailable", "{out}");
    assert!(
        has_error(&out, "changed_line_coverage_unavailable"),
        "{out}"
    );
    assert!(out.contains("src/n.py: "), "{out}");
}
