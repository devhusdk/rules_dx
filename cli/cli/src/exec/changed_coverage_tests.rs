use super::test_support::*;
use dx_error::code::ErrorCode;
use dx_exec_test_reports::changed_lines;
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

fn diff_adding(path: &str, start: u32, count: u32) -> String {
    let body = "+x\n".repeat(usize::try_from(count).expect("count fits usize"));
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -0,0 +{start},{count} @@\n{body}"
    )
}

const OWNS_AB: &str = "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n";
const OWNS_AN: &str = "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/n.py\n";
const HALF_N_LCOV: &str =
    "SF:src/a.py\nDA:1,1\nend_of_record\nSF:src/n.py\nDA:1,1\nDA:2,0\nend_of_record\n";

struct GateCase {
    name: &'static str,
    manifest: &'static str,
    lcov: &'static str,
    sources: &'static [(&'static str, &'static [u8])],
    shallow: bool,
    git: Vec<(i32, String)>,
    minimum: u32,
    code: i32,
    gate: serde_json::Value,
    error: Option<(ErrorCode, &'static str)>,
    lines: &'static [&'static str],
}

fn changes(diff: &str, untracked: &str) -> Vec<(i32, String)> {
    [
        (0i32, "origin/main\n"),
        (0i32, "def456\n"),
        (0i32, "abc123\n"),
        (0i32, diff),
        (0i32, untracked),
    ]
    .into_iter()
    .map(|(code, stdout)| (code, stdout.to_owned()))
    .collect()
}

fn gate(
    result: &str,
    (base, merge_base): (&str, &str),
    minimum: u32,
    (covered, eligible): (u32, u32),
) -> serde_json::Value {
    serde_json::json!({
        "event": "changed_line_coverage",
        "base": base,
        "merge_base": merge_base,
        "minimum": minimum,
        "covered_lines": covered,
        "eligible_lines": eligible,
        "uncovered": [],
        "uninstrumented": [],
        "status": result,
        "dx_version": dx_adopt::DX_VERSION,
    })
}

fn with(mut event: serde_json::Value, key: &str, value: serde_json::Value) -> serde_json::Value {
    event[key] = value;
    event
}

const AGAINST: (&str, &str) = ("origin/main", "abc123");

fn gate_cases() -> Vec<GateCase> {
    let unresolved = ("", "");
    vec![
        GateCase {
            name: "changed-pass",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: false,
            git: changes(&diff_adding("src/a.py", 1, 1), ""),
            minimum: 80,
            code: 0,
            gate: gate("pass", AGAINST, 80, (1, 1)),
            error: None,
            lines: &[
                "changed-line coverage 100.00% (1/1 lines) meets minimum 80% against merge-base abc123",
            ],
        },
        GateCase {
            name: "changed-fail",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: false,
            git: changes(&diff_adding("src/a.py", 1, 2), ""),
            minimum: 80,
            code: 1,
            gate: with(
                gate("fail", AGAINST, 80, (1, 2)),
                "uncovered",
                serde_json::json!([{"path": "src/a.py", "line": 2}]),
            ),
            error: Some((
                ErrorCode::ChangedLineBelowMinimum,
                "changed-line coverage 50.00% (1/2 lines) below minimum 80% against merge-base abc123",
            )),
            lines: &["changed_line_uncovered: src/a.py:2"],
        },
        GateCase {
            name: "changed-config",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: false,
            git: changes(&diff_adding("src/a.py", 2, 1), ""),
            minimum: 100,
            code: 1,
            gate: with(
                gate("fail", AGAINST, 100, (0, 1)),
                "uncovered",
                serde_json::json!([{"path": "src/a.py", "line": 2}]),
            ),
            error: Some((
                ErrorCode::ChangedLineBelowMinimum,
                "changed-line coverage 0.00% (0/1 lines) below minimum 100% against merge-base abc123",
            )),
            lines: &["changed_line_uncovered: src/a.py:2"],
        },
        GateCase {
            name: "changed-readme",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: false,
            git: changes(&diff_adding("README.md", 1, 3), ""),
            minimum: 100,
            code: 0,
            gate: gate("not-applicable", AGAINST, 100, (0, 0)),
            error: None,
            lines: &[
                "changed-line coverage not applicable: no changed executable lines against merge-base abc123",
            ],
        },
        GateCase {
            name: "changed-none",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: false,
            git: changes("", ""),
            minimum: 100,
            code: 0,
            gate: gate("not-applicable", AGAINST, 100, (0, 0)),
            error: None,
            lines: &[
                "changed-line coverage not applicable: no changed executable lines against merge-base abc123",
            ],
        },
        GateCase {
            name: "changed-missing",
            manifest: OWNS_AB,
            lcov: HALF_LCOV,
            sources: &[("src/b.py", b"b = 1\n")],
            shallow: false,
            git: changes(&diff_adding("src/b.py", 1, 1), ""),
            minimum: 1,
            code: 1,
            gate: with(
                gate("incomplete", AGAINST, 1, (0, 0)),
                "uninstrumented",
                serde_json::json!(["src/b.py"]),
            ),
            error: Some((
                ErrorCode::ChangedLineIncomplete,
                "changed sources absent from the coverage report against merge-base abc123: src/b.py",
            )),
            lines: &[],
        },
        GateCase {
            name: "changed-missing-untracked",
            manifest: OWNS_AB,
            lcov: HALF_LCOV,
            sources: &[("src/b.py", b"b = 1\n")],
            shallow: false,
            git: changes("", "src/b.py\0.dx/state\0"),
            minimum: 1,
            code: 1,
            gate: with(
                gate("incomplete", AGAINST, 1, (0, 0)),
                "uninstrumented",
                serde_json::json!(["src/b.py"]),
            ),
            error: Some((
                ErrorCode::ChangedLineIncomplete,
                "changed sources absent from the coverage report against merge-base abc123: src/b.py",
            )),
            lines: &[],
        },
        GateCase {
            name: "changed-untracked",
            manifest: OWNS_AN,
            lcov: HALF_N_LCOV,
            sources: &[("src/n.py", b"a = 1\nb = 2\n")],
            shallow: false,
            git: changes("", "src/n.py\0"),
            minimum: 60,
            code: 1,
            gate: with(
                gate("fail", AGAINST, 60, (1, 2)),
                "uncovered",
                serde_json::json!([{"path": "src/n.py", "line": 2}]),
            ),
            error: Some((
                ErrorCode::ChangedLineBelowMinimum,
                "changed-line coverage 50.00% (1/2 lines) below minimum 60% against merge-base abc123",
            )),
            lines: &["changed_line_uncovered: src/n.py:2"],
        },
        GateCase {
            name: "changed-latin1",
            manifest: OWNS_AN,
            lcov: HALF_N_LCOV,
            sources: &[("src/n.py", b"a = 1\nb = '\xe9'\n")],
            shallow: false,
            git: changes("", "src/n.py\0"),
            minimum: 60,
            code: 1,
            gate: with(
                gate("fail", AGAINST, 60, (1, 2)),
                "uncovered",
                serde_json::json!([{"path": "src/n.py", "line": 2}]),
            ),
            error: Some((
                ErrorCode::ChangedLineBelowMinimum,
                "changed-line coverage 50.00% (1/2 lines) below minimum 60% against merge-base abc123",
            )),
            lines: &["changed_line_uncovered: src/n.py:2"],
        },
        GateCase {
            name: "changed-no-branch",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: false,
            git: vec![(1, String::new()); 5],
            minimum: 80,
            code: 1,
            gate: gate("unavailable", unresolved, 80, (0, 0)),
            error: Some((
                ErrorCode::ChangedLineUnavailable,
                "cannot find the default branch: tried origin/HEAD, origin/main, main, origin/master, master",
            )),
            lines: &[],
        },
        GateCase {
            name: "changed-shallow",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: true,
            git: vec![
                (0, "origin/main\n".to_owned()),
                (0, "def456\n".to_owned()),
                (128, String::new()),
            ],
            minimum: 80,
            code: 1,
            gate: gate("unavailable", unresolved, 80, (0, 0)),
            error: Some((
                ErrorCode::ChangedLineUnavailable,
                "git history is shallow: fetch full history with `git fetch --unshallow`",
            )),
            lines: &[],
        },
        GateCase {
            name: "changed-diff-fails",
            manifest: OWNS_A,
            lcov: HALF_LCOV,
            sources: &[],
            shallow: false,
            git: vec![
                (0, "origin/main\n".to_owned()),
                (0, "def456\n".to_owned()),
                (0, "abc123\n".to_owned()),
                (1, String::new()),
            ],
            minimum: 80,
            code: 1,
            gate: gate("unavailable", AGAINST, 80, (0, 0)),
            error: Some((
                ErrorCode::ChangedLineUnavailable,
                "git diff failed: no Git diagnostic (exit 1)",
            )),
            lines: &[],
        },
    ]
}

fn script(harness: &Harness, git: &[(i32, String)]) {
    for (code, stdout) in git {
        harness.query.script_git(*code, stdout);
    }
}

fn seeded(case: &GateCase, mode: &str, gated: bool) -> Harness {
    let harness = gate_harness(&format!("{}-{mode}", case.name), case.manifest, case.lcov);
    for &(path, bytes) in case.sources {
        drop(dx_testing::write_at(&harness.workspace, path, bytes));
    }
    if case.shallow {
        harness.write_source(".git/shallow", "abc\n");
    }
    if gated {
        script(&harness, &case.git);
        coverage_minimums(
            &harness,
            &format!("coverage_min_changed_lines = {}", case.minimum),
        );
    }
    harness
}

fn gate_event(out: &str) -> serde_json::Value {
    let events = json_events(out);
    let gates = events_of_kind(&events, "changed_line_coverage");
    assert_eq!(gates.len(), 1, "{out}");
    let mut gate = gates[0].clone();
    drop(gate.as_object_mut().expect("object").remove("schema"));
    gate
}

fn errors(out: &str) -> Vec<(String, String)> {
    events_of_kind(&json_events(out), "error")
        .iter()
        .map(|event| {
            (
                event["code"].as_str().expect("code").to_owned(),
                event["message"].as_str().expect("message").to_owned(),
            )
        })
        .collect()
}

fn owned(error: Option<(ErrorCode, &str)>) -> Vec<(String, String)> {
    error
        .iter()
        .map(|&(code, message)| (code.name().to_owned(), message.to_owned()))
        .collect()
}

#[test]
fn the_changed_line_gate_reports_each_outcome_in_text_and_json() {
    for case in gate_cases() {
        let (base_code, _, base_err) =
            seeded(&case, "base", false).run(&["coverage", "--output=text"]);
        assert_eq!(base_code, 0i32, "{}: {base_err}", case.name);
        let (code, _, err) = seeded(&case, "text", true).run(&["coverage", "--output=text"]);
        assert_eq!(code, case.code, "{}: {err}", case.name);
        let gate_text = err.strip_prefix(&base_err).unwrap_or_else(|| {
            panic!(
                "{}: the gate does not follow the coverage report:\n{base_err}---\n{err}",
                case.name
            )
        });
        let expected: String = case
            .error
            .iter()
            .map(|(error_code, message)| format!("dx: {message} ({})\n", error_code.name()))
            .chain(case.lines.iter().map(|line| format!("dx: {line}\n")))
            .chain(
                case.error.map(|(error_code, _)| {
                    format!("{}\n{}\n", error_code.explanation(), error_code.next())
                }),
            )
            .collect();
        assert_eq!(gate_text, expected, "{}", case.name);
        let (json_code, out, _) = seeded(&case, "json", true).run(&["coverage", "--output=json"]);
        assert_eq!(json_code, case.code, "{}: {out}", case.name);
        assert_eq!(gate_event(&out), case.gate, "{}", case.name);
        assert_eq!(errors(&out), owned(case.error), "{}", case.name);
    }
}

#[test]
fn the_changed_lines_come_from_a_relative_diff_against_the_merge_base() {
    let case = gate_cases().swap_remove(0);
    let harness = seeded(&case, "diff", true);
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    let calls = harness.query.git_calls.borrow();
    let diff = calls
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == "-U0"))
        .expect("diff call");
    assert!(diff.iter().any(|arg| arg == "--relative"), "{diff:?}");
    assert_eq!(diff.last().map(String::as_str), Some("abc123"));
}

#[test]
fn check_coverage_phase_applies_the_configured_minimum() {
    let harness_101 = gate_harness("cov-threshold-config-check", OWNS_A, HALF_LCOV);
    coverage_minimums(&harness_101, "coverage_min = 80");
    let check = dx_plan::args::apply_here(
        &invocation(&["check", "--coverage", "--output=json", "//..."]),
        &harness_101.workspace,
        &harness_101.cwd,
    )
    .expect("resolve workspace");
    let phase = check
        .umbrella_request()
        .expect("umbrella")
        .tests
        .expect("coverage phase");
    let runner = harness_101.runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let (code, _, _) = dx_exec_workflow::execute_workflow_phase(
        &phase,
        harness_101.env(&runner, &mut out, &mut err),
    );
    let out_2 = String::from_utf8(out).expect("stdout");
    assert_eq!(code, 1i32, "{out_2}");
    assert_eq!(
        errors(&out_2)
            .iter()
            .map(|(error_code, _)| error_code.as_str())
            .collect::<Vec<_>>(),
        vec![ErrorCode::CoverageBelowMinimum.name()],
        "{out_2}"
    );
}

#[test]
fn without_the_flag_dx_runs_no_git() {
    let harness = gate_harness("changed-absent", OWNS_A, HALF_LCOV);
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    assert!(harness.query.git_calls.borrow().is_empty());
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "changed_line_coverage").is_empty(),
        "{out}"
    );
    let gate_codes = [
        ErrorCode::ChangedLineBelowMinimum,
        ErrorCode::ChangedLineIncomplete,
        ErrorCode::ChangedLineUnavailable,
    ];
    assert!(
        !event_codes(&events)
            .iter()
            .any(|found| gate_codes.iter().any(|gate| gate.name() == *found)),
        "{out}"
    );
}

#[test]
fn real_git_counts_renames_untracked_files_and_a_nested_workspace() {
    let repo = dx_test_scratch::tempdir("dx-exec-test-changed-real-git-");
    let root = repo.path();
    let git = |args: &[&str]| dx_test_git::git_ok(root, root, args);
    let write = |path: &str, text: &str| {
        drop(dx_testing::write_at(root, path, text));
    };
    let body: String = (1i32..=20i32)
        .map(|n| format!("line_{n} = {n}\n"))
        .collect::<Vec<_>>()
        .concat();
    write("ws/src/old.py", &body);
    write("ws/src/keep.py", "a = 1\n");
    write("outside.py", "a = 1\n");
    dx_test_git::init_main(root, root);
    dx_test_git::commit_all(root, root, "base");
    drop(git(&["checkout", "--quiet", "-b", "topic"]));
    drop(git(&["mv", "ws/src/old.py", "ws/src/new.py"]));
    write("ws/src/new.py", &body.replace("line_3 = 3", "line_3 = 33"));
    write("outside.py", "a = 2\n");
    drop(git(&["commit", "--quiet", "-am", "rename"]));
    write("ws/src/my file.py", "x = 1\ny = 2\n");
    write("ws/.cache/dx/state.txt", "ignored\n");
    let workspace = root.join("ws");
    let (branch, base) =
        base::named_base(&workspace, &RealGit).unwrap_or_else(|_| panic!("merge-base"));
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
        let repo = dx_test_scratch::tempdir("dx-exec-test-changed-prefix-config-");
        let root = repo.path();
        fs::create_dir_all(root.join("pkg")).expect("mkdir");
        fs::write(root.join("pkg/A.rs"), "a\nb\n").expect("write");
        dx_test_git::init_main(root, root);
        dx_test_git::commit_all(root, root, "base");
        drop(dx_test_git::git_ok(root, root, &["config", key, "true"]));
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
    assert!(harness.query.git_calls.borrow().is_empty(), "{err}");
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
    dx_test_scratch::obey_permissions();
    let unreadable = fs::read(&full).expect_err("the mode forbids reading");
    script(&harness, &changes("", "src/n.py\0"));
    coverage_minimums(&harness, "coverage_min_changed_lines = 60");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        gate_event(&out),
        gate("unavailable", AGAINST, 60, (0, 0)),
        "{out}"
    );
    assert_eq!(
        errors(&out),
        vec![(
            ErrorCode::ChangedLineUnavailable.name().to_owned(),
            format!("src/n.py: {unreadable}")
        )],
        "{out}"
    );
}
