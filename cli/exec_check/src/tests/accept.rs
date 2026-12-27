use super::support::umbrella_invocation;
use crate::accept::{AcceptEnd, AcceptOptions, Accepted, accept_existing};
use crate::test_support::Harness;
use core::cell::{Cell, RefCell};
use dx_cli_testing::{
    CheckRunner, FakeRunner, builds_checks, check_events, failing_writes, runs_git,
    write_bep_artifact,
};
use dx_cli_testing::{intended_modify, intended_witness};
use dx_digest::blake3;
use dx_error::DxError;
use dx_exec_core::common::Env;
use dx_exec_quality::WriteAtomic;
use dx_exec_quality::accept::{Cause, LeftReason};
use dx_ignore_insert::{Form, LeftReason as InsertReason, Place};
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, Runner};
use dx_process_core::capture;
use dx_test_git::git_ok;
use quality_result::proto;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::{fs, io};

const REASON: &str = "accepted as existing by dx";
const A: &str = "src/a.py";
const B: &str = "src/b.py";
const UNUSED: &str = "import os\nx = 1\nimport sys\n";
const ACCEPTED: &str = "import os  # noqa: F401 accepted as existing by dx\nx = 1\nimport sys  # noqa: F401 accepted as existing by dx\n";

type Lint<'test> = dyn Fn(usize, &str, &str) -> Option<Vec<proto::Diagnostic>> + 'test;
type Covers<'test> = dyn Fn(usize, &str) -> bool + 'test;
type Second<'test> = dyn Fn(usize, &str) -> Option<Vec<u8>> + 'test;
type Reformat<'test> = dyn Fn(usize, &str, &str) -> bool + 'test;

struct RealGit<'inner>(&'inner dyn QueryRunner);

impl QueryRunner for RealGit<'_> {
    fn inner(&self) -> Option<&dyn QueryRunner> {
        Some(self.0)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if !runs_git(argv) {
            return self.0.run_query(argv, cwd);
        }
        let mut command = Command::new(&argv[0]);
        let _git = command.args(&argv[1..]).current_dir(cwd);
        let output = capture::run_captured(&mut command, dx_test_wait::time_left())
            .map_err(io::Error::other)?;
        Ok(QueryResult {
            code: output.code,
            stderr: output.stderr,
            stdout: output.stdout,
        })
    }
}

struct Checks<'test> {
    checked: Vec<&'test str>,
    covers: &'test Covers<'test>,
    drifted: Option<(usize, FakeRunner)>,
    harness: &'test Harness,
    inner: FakeRunner,
    lint: &'test Lint<'test>,
    reformat: &'test Reformat<'test>,
    runs: Cell<usize>,
    second: &'test Second<'test>,
}

impl Runner for Checks<'_> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let run = self.runs.get().saturating_add(1);
        if !builds_checks(argv) {
            return match &self.drifted {
                Some((drifts, drifted)) if *drifts == run => drifted.run(argv, cwd, env),
                _ => self.inner.run(argv, cwd, env),
            };
        }
        self.runs.set(run);
        let sources: Vec<(&str, String)> = self
            .checked
            .iter()
            .filter_map(|path| {
                let text = fs::read_to_string(self.harness.workspace.join(path));
                Some((*path, text.ok()?))
            })
            .collect();
        let snapshots: Vec<proto::FileSnapshot> = sources
            .iter()
            .map(|(path, text)| proto::FileSnapshot {
                digest: blake3(text.as_bytes()).to_vec(),
                path: (*path).to_owned(),
            })
            .collect();
        let reformatted = sources
            .iter()
            .filter(|(path, text)| (self.reformat)(run, path, text))
            .map(|(path, text)| {
                let edit = proto::Edit {
                    end_byte: 1,
                    replacement: b"  ".to_vec(),
                    start_byte: 0,
                };
                Harness::replacement_at(path, blake3(text.as_bytes()).to_vec(), vec![edit])
            })
            .collect();
        let mut format = check_events(self.harness, "format", "", true);
        let typecheck = check_events(self.harness, "typecheck", "", true);
        let linted: Vec<_> = sources
            .iter()
            .map(|(path, text)| (self.lint)(run, path, text))
            .collect();
        let crashed = linted.iter().any(Option::is_none);
        let mut lint = check_events(self.harness, "lint", "", !crashed);
        let covered = snapshots
            .iter()
            .filter(|snapshot| (self.covers)(run, &snapshot.path))
            .cloned()
            .collect();
        for (name, found, changes, checked) in [
            ("format.pb", vec![], reformatted, snapshots),
            (
                "lint.pb",
                linted.into_iter().flatten().flatten().collect(),
                vec![],
                covered,
            ),
        ] {
            let result = Harness::result_full(found, vec![], changes, checked);
            let _uri = write_bep_artifact(self.harness, name, &result);
        }
        for (phase, events) in [("format", &mut format), ("lint", &mut lint)] {
            if let Some(result) = (self.second)(run, phase) {
                let uri = write_bep_artifact(self.harness, &format!("{phase}-2.pb"), &result);
                let mut set: serde_json::Value =
                    serde_json::from_str(&events[0]).expect("result set");
                set["namedSetOfFiles"]["files"]
                    .as_array_mut()
                    .expect("files")
                    .push(serde_json::json!({ "uri": uri }));
                events[0] = set.to_string();
            }
        }
        let built = CheckRunner {
            builds: RefCell::new(Vec::new()),
            events: [format, lint, typecheck].concat(),
            inner: self.harness.runner(),
        };
        built.run(argv, cwd, env)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

struct Setup<'test> {
    checked: Vec<&'test str>,
    covers: &'test Covers<'test>,
    diff_only: bool,
    drifted: Option<(usize, FakeRunner)>,
    reason: &'test str,
    reformat: &'test Reformat<'test>,
    second: &'test Second<'test>,
    write: &'test WriteAtomic,
}

impl Default for Setup<'_> {
    fn default() -> Self {
        Self {
            checked: vec![A, B],
            covers: &|_, _| true,
            diff_only: false,
            drifted: None,
            reason: REASON,
            reformat: &|_, _, _| false,
            second: &|_, _| None,
            write: &dx_atomic_fs::write_atomic,
        }
    }
}

fn checks<'test>(
    harness: &'test Harness,
    lint: &'test Lint<'test>,
    setup: Setup<'test>,
) -> Checks<'test> {
    Checks {
        checked: setup.checked,
        covers: setup.covers,
        drifted: setup.drifted,
        harness,
        inner: harness.runner(),
        lint,
        reformat: setup.reformat,
        runs: Cell::new(0),
        second: setup.second,
    }
}

trait Repo {
    fn accept(&self, lint: &Lint<'_>, setup: Setup<'_>) -> (Result<Accepted, DxError>, usize);
    fn command(&self, lint: &Lint<'_>, flags: &[&str]) -> (i32, String, String);
    fn source(&self, path: &str) -> String;
    fn track(&self, files: &[(&str, &str)]);
}

impl Repo for Harness {
    fn accept(&self, lint: &Lint<'_>, setup: Setup<'_>) -> (Result<Accepted, DxError>, usize) {
        let (diff_only, reason, write) = (setup.diff_only, setup.reason, setup.write);
        let runner = checks(self, lint, setup);
        let request = umbrella_invocation(self, &["check", "//test:corpus"])
            .umbrella_request()
            .expect("umbrella request");
        let forms = [
            Form::new(
                "ruff",
                "# noqa: {rules} {reason}",
                Place::LineEnd,
                &["E999"],
            ),
            Form::new("pydoclint", "# noqa: {rules} {reason}", Place::LineEnd, &[]),
            Form::new("ty", "# ty: ignore[{rules}] {reason}", Place::LineEnd, &[]),
            Form::new(
                "errcheck",
                "//lint:ignore {rules} {reason}",
                Place::LineAbove,
                &[],
            )
            .map(|form| form.with_separator(",")),
            Form::new(
                "dart",
                "// ignore: {rules} -- {reason}",
                Place::LineAbove,
                &[],
            )
            .map(Form::without_errors),
            Form::new(
                "phpstan",
                "// @phpstan-ignore {rule} ({reason})",
                Place::LineAbove,
                &[],
            ),
        ]
        .map(|form| form.expect("form"));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let query_runner = RealGit(&self.query);
        let accepted = accept_existing(
            &request,
            &Env {
                query_runner: &query_runner,
                ..self.env(&runner, &mut out, &mut err)
            },
            AcceptOptions {
                diff_only,
                forms: &forms,
                reason,
                write,
            },
        );
        assert!(out.is_empty() && err.is_empty(), "the caller prints");
        (accepted, runner.runs.get())
    }

    fn command(&self, lint: &Lint<'_>, flags: &[&str]) -> (i32, String, String) {
        let runner = checks(self, lint, Setup::default());
        let invocation = umbrella_invocation(self, &[&["check", "//test:corpus"], flags].concat());
        let query_runner = RealGit(&self.query);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = crate::execute_umbrella(
            &invocation,
            Env {
                query_runner: &query_runner,
                ..self.env(&runner, &mut out, &mut err)
            },
        );
        let text = |bytes| String::from_utf8(bytes).expect("UTF-8");
        (code, text(out), text(err))
    }

    fn source(&self, path: &str) -> String {
        fs::read_to_string(self.workspace.join(path)).expect("source")
    }

    fn track(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            self.write_source(path, text);
        }
        let _added = git_ok(&self.workspace, &self.temp, &["add", "-f", "-A"]);
    }
}

fn repo(name: &str) -> Harness {
    let harness = Harness::umbrella_clean(name);
    harness.track(&[(A, UNUSED), (B, "y = 1\n")]);
    harness
}

fn finding(tool: &str, rule: &str, path: &str, span: (usize, usize)) -> proto::Diagnostic {
    proto::Diagnostic {
        end_byte: Some(span.1 as u64),
        rule_id: rule.to_owned(),
        start_byte: Some(span.0 as u64),
        ..Harness::diagnostic_with(
            proto::Severity::Warning as i32,
            tool,
            path,
            &format!("{rule} found"),
            false,
        )
    }
}

fn on_lines(
    path: &str,
    text: &str,
    (tool, rule): (&str, &str),
    wrong: impl Fn(&str) -> bool,
) -> Vec<proto::Diagnostic> {
    let mut start = 0_usize;
    let mut found = Vec::new();
    for line in text.split_inclusive('\n') {
        if wrong(line) {
            let end = start.saturating_add(line.trim_end().len());
            found.push(finding(tool, rule, path, (start, end)));
        }
        start = start.saturating_add(line.len());
    }
    found
}

fn unused(path: &str, text: &str) -> Vec<proto::Diagnostic> {
    on_lines(path, text, ("ruff", "F401"), |line| {
        line.starts_with("import") && !(line.contains("# noqa: ") && line.contains("F401"))
    })
}

fn accepted_and_left(accepted: &Accepted) -> (usize, Vec<LeftReason>) {
    let tools = accepted.outcome.tools.values();
    let mut count = 0_usize;
    let mut left = Vec::new();
    for tool in tools {
        count = count.saturating_add(tool.accepted.len());
        left.extend(tool.left.iter().map(|held| held.reason));
    }
    (count, left)
}

#[test]
fn findings_of_two_tools_are_accepted_and_a_second_accept_changes_nothing() {
    let harness = repo("accept-two-tools");
    let lint = |_: usize, path: &str, text: &str| {
        let mut found = unused(path, text);
        found.extend(on_lines(path, text, ("ty", "bad-import"), |line| {
            line.starts_with("import sys") && !line.contains("ty: ignore[bad-import]")
        }));
        Some(found)
    };
    let (accepted, runs) = harness.accept(&lint, Setup::default());
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 2));
    assert_eq!(accepted_and_left(&accepted), (3, vec![]));
    assert_eq!(accepted.outcome.tools["ruff"].accepted.len(), 2);
    assert_eq!(accepted.outcome.tools["ty"].accepted.len(), 1);
    let written = harness.source(A);
    assert!(
        lint(0, A, &written).is_some_and(|found| found.is_empty()),
        "{written}"
    );
    let [changed] = accepted.outcome.changed.as_slice() else {
        panic!("one file changes: {:?}", accepted.outcome.changed);
    };
    assert_eq!(
        (changed.path.as_str(), &*changed.original, &*changed.written),
        (A, UNUSED.as_bytes(), written.as_bytes())
    );

    let (again, runs_again) = harness.accept(&lint, Setup::default());
    let again = again.expect("accept");
    assert_eq!((&again.end, runs_again), (&AcceptEnd::Complete, 1));
    assert!(again.outcome.tools.is_empty() && again.outcome.changed.is_empty());
    assert_eq!(harness.source(A), written);
}

#[test]
fn a_go_finding_that_an_ignore_above_moves_down_is_accepted() {
    const GO: &str = "src/a.go";
    let harness = repo("accept-go");
    harness.track(&[(GO, "f()\ng()\nf()\n")]);
    let lint = |_: usize, path: &str, text: &str| {
        let ignored = text.replace("//lint:ignore errcheck accepted as existing by dx\nf", "#");
        let found = on_lines(path, text, ("errcheck", "errcheck"), |line| {
            line == "g()\n" || (line == "f()\n" && ignored.contains("f()"))
        });
        Some(found)
    };
    let go_only = || Setup {
        checked: vec![GO],
        ..Setup::default()
    };
    let (accepted, _) = harness.accept(&lint, go_only());
    let accepted = accepted.expect("accept");
    assert_eq!(
        accepted_and_left(&accepted),
        (2, vec![LeftReason::NotSilenced])
    );
    let written = harness.source(GO);
    assert_eq!(
        written,
        "//lint:ignore errcheck accepted as existing by dx\nf()\ng()\n//lint:ignore errcheck accepted as existing by dx\nf()\n"
    );

    let (again, _) = harness.accept(&lint, go_only());
    assert_eq!(
        accepted_and_left(&again.expect("accept")),
        (0, vec![LeftReason::NotSilenced])
    );
    assert_eq!(harness.source(GO), written);
}

#[test]
fn a_php_error_is_accepted_and_a_dart_error_is_left() {
    const DART: &str = "src/a.dart";
    const PHP: &str = "src/a.php";
    let harness = repo("accept-errors");
    harness.track(&[(DART, "f();\n"), (PHP, "<?php\nf();\n")]);
    let lint = |_: usize, path: &str, text: &str| {
        let ignore = "// @phpstan-ignore return.type (accepted as existing by dx)";
        let rule = if path == PHP {
            ("phpstan", "phpstan/return.type")
        } else {
            ("dart", "return_of_invalid_type")
        };
        let mut found = on_lines(path, text, rule, |line| {
            line == "f();\n" && !text.contains(ignore)
        });
        for diagnostic in &mut found {
            diagnostic.severity = proto::Severity::Error as i32;
        }
        Some(found)
    };
    let setup = Setup {
        checked: vec![DART, PHP],
        ..Setup::default()
    };
    let (accepted, _) = harness.accept(&lint, setup);
    assert_eq!(
        accepted_and_left(&accepted.expect("accept")),
        (1, vec![LeftReason::Insert(InsertReason::NeverAccepted)])
    );
    assert_eq!(harness.source(DART), "f();\n");
    assert_eq!(
        harness.source(PHP),
        "<?php\n// @phpstan-ignore return.type (accepted as existing by dx)\nf();\n"
    );
}

#[test]
fn a_comment_the_tool_does_not_honour_is_undone_alone() {
    let harness = repo("accept-not-silenced");
    let lint = |_: usize, path: &str, text: &str| {
        Some(on_lines(path, text, ("ruff", "F401"), |line| {
            line.starts_with("import sys") || (line.starts_with("import") && !line.contains("noqa"))
        }))
    };
    let (accepted, runs) = harness.accept(&lint, Setup::default());
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 3));
    assert_eq!(
        accepted_and_left(&accepted),
        (1, vec![LeftReason::NotSilenced])
    );
    assert_eq!(
        harness.source(A),
        "import os  # noqa: F401 accepted as existing by dx\nx = 1\nimport sys\n"
    );
}

#[test]
fn two_tools_that_share_a_comment_stand_or_fall_together() {
    for honoured in [true, false] {
        let harness = repo("accept-shared-comment");
        harness.track(&[(A, "import os\n")]);
        let lint = |_: usize, path: &str, text: &str| {
            let mut found = unused(path, text);
            found.extend(on_lines(path, text, ("pydoclint", "DOC101"), |line| {
                line.starts_with("import") && !(honoured && line.contains("DOC101"))
            }));
            Some(found)
        };
        let (accepted, runs) = harness.accept(&lint, Setup::default());
        let accepted = accepted.expect("accept");
        assert_eq!(accepted.end, AcceptEnd::Complete);
        let fates = ["pydoclint", "ruff"].map(|tool| {
            let tool = &accepted.outcome.tools[tool];
            let left: Vec<_> = tool.left.iter().map(|left| left.reason).collect();
            (tool.accepted.len(), left)
        });
        if honoured {
            assert_eq!((runs, fates), (2, [(1, vec![]), (1, vec![])]));
            assert_eq!(harness.source(A).matches("noqa").count(), 1);
        } else {
            let want = [
                (0, vec![LeftReason::NotSilenced]),
                (0, vec![LeftReason::SharedIgnore]),
            ];
            assert_eq!((runs, fates), (3, want));
            assert_eq!(harness.source(A), "import os\n");
        }
    }
}

#[test]
fn a_comment_that_causes_another_finding_on_its_line_is_undone_alone() {
    let harness = repo("accept-new-on-line");
    let lint = |_: usize, path: &str, text: &str| {
        let mut found = unused(path, text);
        found.extend(on_lines(path, text, ("ruff", "E501"), |line| {
            line.starts_with("import sys") && line.len() > 40
        }));
        Some(found)
    };
    let (accepted, runs) = harness.accept(&lint, Setup::default());
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 3));
    assert_eq!(
        accepted_and_left(&accepted),
        (1, vec![LeftReason::OtherFindings])
    );
    assert!(harness.source(A).ends_with("x = 1\nimport sys\n"));
}

#[test]
fn a_comment_the_formatter_would_rewrite_is_undone() {
    let harness = repo("accept-unformatted-after");
    let (accepted, runs) = harness.accept(
        &|_, path, text| Some(unused(path, text)),
        Setup {
            reformat: &|_, _, text| text.starts_with("import os  #"),
            ..Setup::default()
        },
    );
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 3));
    assert_eq!(
        accepted_and_left(&accepted),
        (1, vec![LeftReason::OtherFindings])
    );
    assert!(
        harness
            .source(A)
            .starts_with("import os\nx = 1\nimport sys  # noqa")
    );
}

#[test]
fn a_file_that_still_differs_after_the_third_run_gets_its_bytes_back() {
    let harness = repo("accept-third-run");
    harness.track(&[(B, "import re\n")]);
    let lint = |run: usize, path: &str, text: &str| {
        let mut found = unused(path, text);
        if path == A {
            found.extend(on_lines(path, text, ("ruff", "E501"), |line| match run {
                2 => line.starts_with("import sys"),
                3 => line.starts_with("import os"),
                _ => false,
            }));
        }
        Some(found)
    };
    let (accepted, runs) = harness.accept(&lint, Setup::default());
    let accepted = accepted.expect("accept");
    assert_eq!(
        (&accepted.end, runs),
        (&AcceptEnd::Unchecked, 3),
        "the last run saw a file that dx restored after it"
    );
    assert_eq!(
        accepted_and_left(&accepted),
        (1, vec![LeftReason::OtherFindings; 2])
    );
    assert_eq!(harness.source(A), UNUSED);
    assert!(harness.source(B).starts_with("import re  # noqa: F401"));
}

#[test]
fn a_changed_finding_in_an_untouched_file_restores_every_file_and_is_named() {
    for appears in [true, false] {
        let harness = repo("accept-elsewhere");
        let lint = |run: usize, path: &str, text: &str| {
            let mut found = unused(path, text);
            if (run > 1) == appears {
                found.extend(on_lines(path, text, ("eslint", "no-var"), |line| {
                    line.starts_with("y = 1")
                }));
            }
            Some(found)
        };
        let (accepted, _) = harness.accept(&lint, Setup::default());
        let accepted = accepted.expect("accept");
        let ruff = &accepted.outcome.tools["ruff"];
        let left: Vec<_> = ruff.left.iter().map(|left| left.reason).collect();
        assert_eq!(left, [LeftReason::OtherFindings; 2]);
        assert_eq!(harness.source(A), UNUSED);
        let (event, seen) = match accepted.outcome.causes.as_slice() {
            [Cause::Appeared(event)] => (event, true),
            [Cause::Disappeared(event)] => (event, false),
            causes => panic!("{causes:?}"),
        };
        assert_eq!(seen, appears);
        assert_eq!(event.path.as_deref(), Some(B));
        assert_eq!(event.rule.as_deref(), Some("no-var"));
    }
}

#[test]
fn a_changed_generate_result_restores_every_file() {
    let mut harness = repo("accept-generates");
    harness.generate_code = Some(1i32);
    harness.patch = Some(b"--- a\n+++ b\n".to_vec());
    let intended = harness.intended.replace(intended_witness(
        "check",
        true,
        &intended_modify("src/BUILD.bazel", b"old\n", b"new\n"),
        "",
    ));
    let drifted = harness.runner();
    harness.generate_code = None;
    harness.patch = None;
    harness.intended = intended;
    let (accepted, runs) = harness.accept(
        &|_, path, text| Some(unused(path, text)),
        Setup {
            drifted: Some((2, drifted)),
            ..Setup::default()
        },
    );
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 3));
    assert_eq!(accepted.outcome.causes, [Cause::Generation]);
    assert_eq!(
        accepted_and_left(&accepted),
        (0, vec![LeftReason::OtherFindings; 2])
    );
    assert_eq!(harness.source(A), UNUSED);
}

#[test]
fn a_file_one_phase_no_longer_covers_is_unproven() {
    let harness = repo("accept-uncovered");
    let (accepted, runs) = harness.accept(
        &|run, path, text| Some(if run == 2 { vec![] } else { unused(path, text) }),
        Setup {
            covers: &|run, path| run != 2 || path != A,
            ..Setup::default()
        },
    );
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 3));
    assert_eq!(
        accepted_and_left(&accepted),
        (0, vec![LeftReason::Unproven; 2])
    );
    assert_eq!(harness.source(A), UNUSED);
}

#[test]
fn a_file_two_checks_of_one_phase_read_differently_is_not_proven() {
    for (disagrees_in, reason) in [(1, LeftReason::FileChanged), (2, LeftReason::Unproven)] {
        let harness = repo("accept-mixed");
        let other = Harness::result_full(
            vec![],
            vec![],
            vec![],
            vec![proto::FileSnapshot {
                digest: blake3(b"other").to_vec(),
                path: A.to_owned(),
            }],
        );
        let (accepted, _) = harness.accept(
            &|_, path, text| Some(unused(path, text)),
            Setup {
                second: &|run, phase| {
                    (run == disagrees_in && phase == "lint").then(|| other.clone())
                },
                ..Setup::default()
            },
        );
        let accepted = accepted.expect("accept");
        assert_eq!(accepted_and_left(&accepted), (0, vec![reason; 2]));
        assert_eq!(harness.source(A), UNUSED);
    }
}

#[test]
fn a_file_two_formatters_disagree_on_is_unformatted() {
    for (disagree_in, reason) in [(1, LeftReason::Unformatted), (2, LeftReason::OtherFindings)] {
        let harness = repo("accept-formatters");
        let second = |run: usize, phase: &str| {
            (run == disagree_in && phase == "format").then(|| {
                let edit = proto::Edit {
                    end_byte: 1,
                    replacement: b"other".to_vec(),
                    start_byte: 0,
                };
                let digest = blake3(harness.source(A).as_bytes()).to_vec();
                let change = Harness::replacement_at(A, digest.clone(), vec![edit]);
                let snapshot = proto::FileSnapshot {
                    digest,
                    path: A.to_owned(),
                };
                Harness::result_full(vec![], vec![], vec![change], vec![snapshot])
            })
        };
        let (accepted, _) = harness.accept(
            &|_, path, text| Some(unused(path, text)),
            Setup {
                reformat: &|run, path, _| run == disagree_in && path == A,
                second: &second,
                ..Setup::default()
            },
        );
        let accepted = accepted.expect("accept");
        assert_eq!(accepted_and_left(&accepted), (0, vec![reason; 2]));
        assert_eq!(harness.source(A), UNUSED);
    }
}

#[test]
fn a_run_that_crashes_leaves_every_file_as_it_was() {
    for crash in [1, 2, 3] {
        let harness = repo("accept-crash");
        let lint = |run: usize, path: &str, text: &str| {
            let stubborn = on_lines(path, text, ("ruff", "F401"), |line| {
                line.starts_with("import sys") || line == "import os\n"
            });
            (run != crash).then_some(stubborn)
        };
        let (accepted, runs) = harness.accept(&lint, Setup::default());
        let accepted = accepted.expect("accept");
        assert_eq!((&accepted.end, runs), (&AcceptEnd::Incomplete, crash));
        assert_eq!(harness.source(A), UNUSED, "crash in run {crash}");
        assert!(accepted.outcome.changed.is_empty() && accepted.outcome.not_restored.is_empty());
        let (count, left) = accepted_and_left(&accepted);
        assert_eq!(count, 0);
        assert_eq!(left.is_empty(), crash == 1, "{left:?}");
    }
}

#[test]
fn a_file_the_user_changes_during_a_run_keeps_their_text() {
    for (edited_in, crashes) in [(1, false), (2, false), (2, true)] {
        let harness = repo("accept-user-edit");
        harness.track(&[(B, "import re\n")]);
        let lint = |run: usize, path: &str, text: &str| {
            if run == edited_in && path == A {
                harness.write_source(A, "mine = 1\n");
            }
            (run == 1 || !crashes).then(|| unused(path, text))
        };
        let (accepted, runs) = harness.accept(&lint, Setup::default());
        let accepted = accepted.expect("accept");
        assert_eq!(runs, if edited_in == 2 && !crashes { 3 } else { 2 });
        assert_eq!(harness.source(A), "mine = 1\n");
        let ruff = &accepted.outcome.tools["ruff"];
        let changed: Vec<_> = ruff
            .left
            .iter()
            .filter(|left| left.reason == LeftReason::FileChanged)
            .map(|left| left.finding.path.as_deref())
            .collect();
        assert_eq!(changed, [Some(A); 2], "run {edited_in}, crash {crashes}");
        assert_eq!(
            Vec::from_iter(&accepted.outcome.not_restored),
            if edited_in == 1 { vec![] } else { vec![A] }
        );
        assert_eq!(harness.source(B) == "import re\n", crashes);
    }
}

#[test]
fn a_file_that_is_gone_or_unreadable_after_a_run_says_which() {
    for (gone, lost_in, crashes) in [
        (true, 1, false),
        (true, 2, false),
        (true, 2, true),
        (false, 1, false),
        (false, 2, false),
        (false, 2, true),
    ] {
        let harness = repo("accept-gone");
        let file = harness.workspace.join(A);
        let lint = |run: usize, path: &str, text: &str| {
            if run == lost_in && path == A {
                fs::remove_file(&file).expect("remove");
                if !gone {
                    fs::create_dir_all(&file).expect("folder");
                }
            }
            (run == 1 || !crashes).then(|| unused(path, text))
        };
        let (accepted, _) = harness.accept(&lint, Setup::default());
        let accepted = accepted.expect("accept");
        let reason = if gone {
            LeftReason::Missing
        } else {
            LeftReason::Unreadable
        };
        assert_eq!(accepted_and_left(&accepted), (0, vec![reason; 2]));
        assert_eq!(
            Vec::from_iter(&accepted.outcome.not_restored),
            if gone || lost_in == 1 {
                vec![]
            } else {
                vec![A]
            },
            "lost in run {lost_in}, crash {crashes}"
        );
    }
}

#[test]
fn a_diff_reports_the_change_and_writes_nothing() {
    let harness = repo("accept-diff");
    let (accepted, runs) = harness.accept(
        &|_, path, text| Some(unused(path, text)),
        Setup {
            diff_only: true,
            write: &|path, _| panic!("a diff writes {}", path.display()),
            ..Setup::default()
        },
    );
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 1));
    assert_eq!(accepted_and_left(&accepted), (2, vec![]));
    assert_eq!(accepted.outcome.changed[0].written, ACCEPTED.as_bytes());
    assert_eq!(harness.source(A), UNUSED);
}

#[test]
fn a_finding_that_cannot_be_accepted_says_why() {
    let harness = repo("accept-reasons");
    let import = "import os\n";
    harness.track(&[
        (
            ".gitattributes",
            "src/made.py linguist-generated\nsrc/copied.py linguist-vendored=true\n",
        ),
        (".dx/tool.py", import),
        ("src/copied.py", import),
        ("src/late.py", import),
        ("src/made.py", import),
        ("src/note.ipynb", import),
        ("src/page.js", import),
        ("src/ragged.py", import),
        ("src/syntax.py", import),
        ("src/unchecked.py", import),
    ]);
    harness.write_source("src/new.py", import);
    let cases = [
        (".dx/tool.py", "ruff", "F401", LeftReason::DxGenerated),
        ("src/copied.py", "ruff", "F401", LeftReason::LinguistMarked),
        ("src/late.py", "ruff", "F401", LeftReason::FileChanged),
        ("src/made.py", "ruff", "F401", LeftReason::LinguistMarked),
        ("src/new.py", "ruff", "F401", LeftReason::Untracked),
        ("src/note.ipynb", "ruff", "F401", LeftReason::Notebook),
        ("src/page.js", "ruff", "F401", LeftReason::UnsupportedFile),
        (
            "src/page.js",
            "eslint",
            "no-var",
            LeftReason::Insert(InsertReason::NoForm),
        ),
        ("src/ragged.py", "ruff", "F401", LeftReason::Unformatted),
        (
            "src/syntax.py",
            "ruff",
            "E999",
            LeftReason::Insert(InsertReason::NeverAccepted),
        ),
        ("src/unchecked.py", "ruff", "F401", LeftReason::NoDigest),
        (
            "src/unchecked.py",
            "eslint",
            "no-var",
            LeftReason::Insert(InsertReason::NoForm),
        ),
    ];
    let mut paths: Vec<&str> = cases.iter().map(|case| case.0).collect();
    paths.dedup();
    paths.retain(|path| *path != "src/unchecked.py");
    let lint = |_: usize, path: &str, _: &str| {
        if path == "src/late.py" {
            harness.write_source(path, "mine = 1\n");
        }
        let unchecked = path == "src/syntax.py";
        Some(
            cases
                .iter()
                .filter(|case| case.0 == path || (unchecked && case.0 == "src/unchecked.py"))
                .map(|&(path, tool, rule, _)| finding(tool, rule, path, (0, 9)))
                .collect(),
        )
    };
    let (accepted, runs) = harness.accept(
        &lint,
        Setup {
            checked: paths,
            reformat: &|_, path, _| path == "src/ragged.py",
            ..Setup::default()
        },
    );
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 1));
    let left: Vec<_> = accepted
        .outcome
        .tools
        .values()
        .flat_map(|tool| &tool.left)
        .collect();
    assert_eq!(left.len(), cases.len());
    for (path, tool, _, reason) in cases {
        assert!(
            left.iter().any(|left| {
                left.finding.path.as_deref() == Some(path)
                    && left.finding.tool == tool
                    && left.reason == reason
            }),
            "{path} {tool}: {reason:?} not in {left:?}"
        );
    }
}

#[test]
fn a_failed_write_leaves_that_file_and_accepts_the_rest() {
    let harness = repo("accept-write-fails");
    harness.track(&[(B, "import re\n")]);
    let (accepted, _) = harness.accept(
        &|_, path, text| Some(unused(path, text)),
        Setup {
            write: &failing_writes(&[harness.workspace.join(A)]),
            ..Setup::default()
        },
    );
    let accepted = accepted.expect("accept");
    assert_eq!(accepted.end, AcceptEnd::Complete);
    assert_eq!(
        accepted_and_left(&accepted),
        (1, vec![LeftReason::NotWritten; 2])
    );
    assert_eq!(harness.source(A), UNUSED);
}

#[test]
fn a_write_that_fails_after_it_replaced_the_file_counts_as_done() {
    let write = |path: &Path, bytes: &[u8]| {
        dx_atomic_fs::write_atomic(path, bytes)?;
        Err(io::Error::other("the folder did not sync"))
    };
    for honoured in [true, false] {
        let harness = repo("accept-write-late");
        let lint = |_: usize, path: &str, text: &str| {
            Some(on_lines(path, text, ("ruff", "F401"), |line| {
                line.starts_with("import") && !(honoured && line.contains("F401"))
            }))
        };
        let (accepted, _) = harness.accept(
            &lint,
            Setup {
                write: &write,
                ..Setup::default()
            },
        );
        let accepted = accepted.expect("accept");
        assert_eq!(accepted.end, AcceptEnd::Complete);
        assert_eq!(accepted.outcome.not_restored.len(), 0);
        if honoured {
            assert_eq!(accepted_and_left(&accepted), (2, vec![]));
            assert_eq!(harness.source(A), ACCEPTED);
        } else {
            let left = vec![LeftReason::NotSilenced; 2];
            assert_eq!(accepted_and_left(&accepted), (0, left));
            assert_eq!(harness.source(A), UNUSED);
        }
    }
}

#[test]
fn a_restore_that_fails_names_the_file_and_the_ignores_it_left() {
    for crashes in [true, false] {
        let harness = repo("accept-restore-fails");
        let write = |path: &Path, bytes: &[u8]| {
            if fs::read_to_string(path)?.contains("noqa") {
                return Err(io::Error::other("the disk is full"));
            }
            dx_atomic_fs::write_atomic(path, bytes)
        };
        let lint = |run: usize, path: &str, text: &str| {
            let found = on_lines(path, text, ("ruff", "F401"), |line| {
                line.starts_with("import")
            });
            (run == 1 || !crashes).then_some(found)
        };
        let (accepted, _) = harness.accept(
            &lint,
            Setup {
                write: &write,
                ..Setup::default()
            },
        );
        let accepted = accepted.expect("accept");
        let left = if crashes {
            LeftReason::NotRestored
        } else {
            LeftReason::NotSilenced
        };
        assert_eq!(accepted_and_left(&accepted), (0, vec![left; 2]));
        assert_eq!(Vec::from_iter(&accepted.outcome.not_restored), [A]);
        assert_eq!(harness.source(A), ACCEPTED);
        assert_eq!(accepted.outcome.changed, []);
    }
}

#[test]
fn a_failed_rewrite_after_an_undo_leaves_the_original_file() {
    let harness = repo("accept-rewrite-fails");
    let write = |path: &Path, bytes: &[u8]| {
        if String::from_utf8_lossy(bytes).matches("noqa").count() == 1 {
            return Err(io::Error::other("the disk is full"));
        }
        dx_atomic_fs::write_atomic(path, bytes)
    };
    let lint = |_: usize, path: &str, text: &str| {
        Some(on_lines(path, text, ("ruff", "F401"), |line| {
            line.starts_with("import sys") || line == "import os\n"
        }))
    };
    let (accepted, runs) = harness.accept(
        &lint,
        Setup {
            write: &write,
            ..Setup::default()
        },
    );
    let accepted = accepted.expect("accept");
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 3));
    assert_eq!(
        accepted_and_left(&accepted),
        (0, vec![LeftReason::NotWritten, LeftReason::NotSilenced])
    );
    assert_eq!(harness.source(A), UNUSED);
    assert_eq!(accepted.outcome.not_restored.len(), 0);
}

#[test]
fn a_refused_reason_stops_before_the_first_run() {
    let harness = repo("accept-reason");
    let (accepted, runs) = harness.accept(
        &|_, path, text| Some(unused(path, text)),
        Setup {
            reason: "two\nlines",
            ..Setup::default()
        },
    );
    let error = accepted.expect_err("refused").to_string();
    assert!(error.contains(r"two\nlines"), "{error}");
    assert_eq!(runs, 0);
    assert_eq!(harness.source(A), UNUSED);
}

#[test]
fn a_repository_git_cannot_read_is_left_alone() {
    let harness = repo("accept-no-git");
    fs::write(harness.workspace.join(".git/index"), "broken").expect("index");
    let (accepted, runs) =
        harness.accept(&|_, path, text| Some(unused(path, text)), Setup::default());
    let accepted = accepted.expect("accept");
    assert!(
        matches!(accepted.end, AcceptEnd::Failed(_)),
        "{:?}",
        accepted.end
    );
    assert_eq!(runs, 1);
    assert_eq!(
        accepted_and_left(&accepted),
        (0, vec![LeftReason::Unproven; 2])
    );
    assert_eq!(harness.source(A), UNUSED);
}

#[test]
fn the_command_accepts_and_exits_like_a_check_of_what_is_left() {
    let harness = repo("accept-command");
    let lint = |_: usize, path: &str, text: &str| Some(unused(path, text));
    let (code, out, err) = harness.command(&lint, &["--accept-existing"]);
    assert_eq!((code, harness.source(A).as_str()), (0, ACCEPTED), "{err}");
    assert!(out.contains("ruff: accepted 2, left 0\n"), "{out}");
    assert!(!out.contains("F401 found"), "{out}");

    let (again, out_again, err_again) = harness.command(&lint, &["--accept-existing"]);
    assert_eq!((again, harness.source(A).as_str()), (0, ACCEPTED));
    assert!(!out_again.contains("accepted"), "{out_again}{err_again}");

    let (checked, _, _) = harness.command(&lint, &[]);
    assert_eq!(checked, 0);
    harness.track(&[(B, "import re\n")]);
    let (failed, shown, _) = harness.command(&lint, &[]);
    assert_eq!(failed, 1);
    assert!(shown.contains("F401 found"), "{shown}");
}

#[test]
fn the_command_writes_the_given_reason() {
    let harness = repo("accept-command-reason");
    let lint = |_: usize, path: &str, text: &str| Some(unused(path, text));
    let flags = ["--accept-existing", "--reason", "old import"];
    let (code, _, err) = harness.command(&lint, &flags);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        harness.source(A),
        ACCEPTED.replace(REASON, "old import"),
        "{err}"
    );
}

#[test]
fn the_command_refuses_a_reason_an_ignore_cannot_carry() {
    let harness = repo("accept-command-refused");
    let lint = |_: usize, path: &str, text: &str| Some(unused(path, text));
    for output in ["text", "json"] {
        let flags = [
            "--accept-existing",
            "--reason",
            "why # noqa",
            "--output",
            output,
        ];
        let (code, _, err) = harness.command(&lint, &flags);
        assert_eq!((code, harness.source(A).as_str()), (2, UNUSED));
        assert!(err.contains("why # noqa"), "{err}");
    }
}

#[test]
fn the_command_shows_a_patch_and_writes_nothing_with_diff() {
    let harness = repo("accept-command-diff");
    let lint = |_: usize, path: &str, text: &str| Some(unused(path, text));
    let (code, out, err) = harness.command(&lint, &["--accept-existing", "--diff"]);
    assert_eq!((code, harness.source(A).as_str()), (1, UNUSED), "{err}");
    assert!(out.starts_with("--- a/src/a.py\n+++ b/src/a.py\n"), "{out}");
    assert!(
        out.contains("+import os  # noqa: F401 accepted as existing by dx\n"),
        "{out}"
    );
    assert!(err.contains("ruff: would accept 2, left 0"), "{err}");
}

#[test]
fn the_command_reports_each_tool_in_json() {
    let harness = repo("accept-command-json");
    let lint = |_: usize, path: &str, text: &str| {
        let mut found = unused(path, text);
        found.extend(on_lines(path, text, ("ruff", "invalid-syntax"), |line| {
            line.starts_with("x =")
        }));
        Some(found)
    };
    let (code, out, err) = harness.command(&lint, &["--accept-existing", "--output=json"]);
    assert_eq!(code, 1, "{err}");
    let events: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("event"))
        .collect();
    let named = |name: &str| events.iter().filter(|event| event["event"] == name).count();
    assert_eq!(
        (named("command_started"), named("command_finished")),
        (1, 1)
    );
    let accepted = events
        .iter()
        .find(|event| event["event"] == "findings_accepted")
        .expect("findings_accepted");
    assert_eq!(
        (&accepted["tool"], &accepted["accepted"]),
        (&"ruff".into(), &2.into())
    );
    assert_eq!(
        accepted["left"],
        serde_json::json!([{"reason": "never_accepted", "count": 1}])
    );
    let last = events.last().expect("events");
    assert_eq!(
        (&last["event"], &last["exit_code"]),
        (&"command_finished".into(), &1.into())
    );
    let phases = last["phases"].as_array().expect("phases");
    let phases: Vec<&str> = phases
        .iter()
        .filter_map(|entry| entry["phase"].as_str())
        .collect();
    assert_eq!(
        phases,
        ["generate", "build", "format", "lint", "typecheck"],
        "{out}"
    );
}

#[test]
fn the_command_names_the_finding_that_undid_the_ignores() {
    let harness = repo("accept-command-cause");
    let lint = |run: usize, path: &str, text: &str| {
        let mut found = unused(path, text);
        if path == B && run.is_multiple_of(2) {
            found.push(finding("flaky", "F1", B, (0, 1)));
        }
        Some(found)
    };
    let (code, _, err) = harness.command(&lint, &["--accept-existing"]);
    assert_eq!((code, harness.source(A).as_str()), (1, UNUSED), "{err}");
    assert!(err.contains("flaky F1 in src/b.py appeared"), "{err}");
}

#[test]
fn the_command_fails_when_an_ignore_goes_after_the_last_run() {
    let harness = repo("accept-command-unchecked");
    let lint = |run: usize, path: &str, text: &str| {
        if run == 3 && path == A {
            harness.write_source(A, UNUSED);
            return Some(vec![]);
        }
        let mut found = unused(path, text);
        if run == 2 {
            found.extend(on_lines(path, text, ("ruff", "E501"), |line| {
                line.starts_with("import sys")
            }));
        }
        Some(found)
    };
    let (code, out, err) = harness.command(&lint, &["--accept-existing"]);
    assert_eq!((code, harness.source(A).as_str()), (1, UNUSED), "{err}");
    assert!(out.contains("ruff: accepted 0, left 2"), "{out}");
    assert!(
        err.contains("the findings above are not the current ones: run `dx check` again"),
        "{err}"
    );
}

#[test]
fn a_file_no_target_checks_fails_the_command_but_not_the_accept() {
    for output in ["text", "json"] {
        let harness = repo(&format!("accept-command-unplaced-{output}"));
        harness.track(&[
            (
                "BUILD.bazel",
                "load(\"@rules_dx//core:defs.bzl\", \"yaml_library\")\n",
            ),
            ("test/BUILD.bazel", ""),
            ("test/a.yaml", "a: 1\n"),
        ]);
        harness.query.stand_sources(0, &["//test:corpus"]);
        let lint = |_: usize, path: &str, text: &str| Some(unused(path, text));
        let flags = ["//test/...", "--accept-existing", "--output", output];
        let (code, out, err) = harness.command(&lint, &flags);
        assert_eq!(
            (code, harness.source(A).as_str()),
            (1, ACCEPTED),
            "{out}{err}"
        );
        let shown = if output == "json" { &out } else { &err };
        assert!(shown.contains("files_unchecked"), "{out}{err}");
        assert!(!err.contains("did not finish"), "{err}");

        let (checked, _, _) = harness.command(&lint, &["//test/..."]);
        assert_eq!(checked, code);
    }
}

#[test]
fn a_finding_left_fails_the_command_only_at_the_fail_on_severity() {
    let harness = repo("accept-command-fail-on");
    let lint = |_: usize, path: &str, text: &str| {
        let mut found = on_lines(path, text, ("other", "O1"), |line| line.starts_with("x ="));
        for diagnostic in &mut found {
            diagnostic.severity = proto::Severity::Info as i32;
        }
        Some(found)
    };
    for (fail_on, want) in [("info", 1), ("warning", 0), ("error", 0)] {
        let flags = ["--accept-existing", "--fail-on", fail_on];
        let (code, out, err) = harness.command(&lint, &flags);
        assert_eq!(code, want, "{fail_on}: {out}{err}");
        assert!(out.contains("other: accepted 0, left 1"), "{out}");
    }
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_to_an_accepted_file_is_left_as_a_link() {
    const LINK: &str = "src/0.py";
    let harness = repo("accept-symbolic-link");
    std::os::unix::fs::symlink("a.py", harness.workspace.join(LINK)).expect("link");
    harness.track(&[]);
    let lint = |_: usize, path: &str, text: &str| Some(unused(path, text));
    let setup = Setup {
        checked: vec![LINK, A, B],
        ..Setup::default()
    };
    let (accepted, _) = harness.accept(&lint, setup);
    let accepted = accepted.expect("accept");
    assert_eq!(accepted.end, AcceptEnd::Complete);
    assert_eq!(
        accepted_and_left(&accepted),
        (2, vec![LeftReason::SymbolicLink, LeftReason::SymbolicLink])
    );
    assert!(accepted.outcome.not_restored.is_empty());
    assert_eq!(harness.source(A), ACCEPTED);
}
