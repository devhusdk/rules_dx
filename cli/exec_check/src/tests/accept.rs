use super::support::umbrella_invocation;
use crate::accept::{AcceptEnd, AcceptOptions, Accepted, accept_existing};
use crate::test_support::Harness;
use core::cell::{Cell, RefCell};
use dx_cli_testing::{
    CheckRunner, FakeRunner, builds_checks, check_events, failing_writes, runs_git,
    write_bep_artifact,
};
use dx_digest::blake3;
use dx_error::DxError;
use dx_exec_core::common::Env;
use dx_exec_quality::WriteAtomic;
use dx_exec_quality::accept::LeftReason;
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
    harness: &'test Harness,
    inner: FakeRunner,
    lint: &'test Lint<'test>,
    reformat: &'test Reformat<'test>,
    runs: Cell<usize>,
}

impl Runner for Checks<'_> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if !builds_checks(argv) {
            return self.inner.run(argv, cwd, env);
        }
        let run = self.runs.get().saturating_add(1);
        self.runs.set(run);
        let sources: Vec<(&str, String)> = self
            .checked
            .iter()
            .map(|path| (*path, self.harness.source(path)))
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
        let format = check_events(self.harness, "format", "", true);
        let typecheck = check_events(self.harness, "typecheck", "", true);
        let linted: Vec<_> = sources
            .iter()
            .map(|(path, text)| (self.lint)(run, path, text))
            .collect();
        let crashed = linted.iter().any(Option::is_none);
        let lint = check_events(self.harness, "lint", "", !crashed);
        for (name, found, changes) in [
            ("format.pb", vec![], reformatted),
            (
                "lint.pb",
                linted.into_iter().flatten().flatten().collect(),
                vec![],
            ),
        ] {
            let result = Harness::result_full(found, vec![], changes, snapshots.clone());
            let _uri = write_bep_artifact(self.harness, name, &result);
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
    diff_only: bool,
    reason: &'test str,
    reformat: &'test Reformat<'test>,
    write: &'test WriteAtomic,
}

impl Default for Setup<'_> {
    fn default() -> Self {
        Self {
            checked: vec![A, B],
            diff_only: false,
            reason: REASON,
            reformat: &|_, _, _| false,
            write: &dx_atomic_fs::write_atomic,
        }
    }
}

trait Repo {
    fn accept(&self, lint: &Lint<'_>, setup: Setup<'_>) -> (Result<Accepted, DxError>, usize);
    fn source(&self, path: &str) -> String;
    fn track(&self, files: &[(&str, &str)]);
}

impl Repo for Harness {
    fn accept(&self, lint: &Lint<'_>, setup: Setup<'_>) -> (Result<Accepted, DxError>, usize) {
        let runner = Checks {
            checked: setup.checked,
            harness: self,
            inner: self.runner(),
            lint,
            reformat: setup.reformat,
            runs: Cell::new(0),
        };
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
                diff_only: setup.diff_only,
                forms: &forms,
                reason: setup.reason,
                write: setup.write,
            },
        );
        assert!(out.is_empty() && err.is_empty(), "the caller prints");
        (accepted, runner.runs.get())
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
    assert_eq!((&accepted.end, runs), (&AcceptEnd::Complete, 3));
    assert_eq!(
        accepted_and_left(&accepted),
        (1, vec![LeftReason::OtherFindings; 2])
    );
    assert_eq!(harness.source(A), UNUSED);
    assert!(harness.source(B).starts_with("import re  # noqa: F401"));
}

#[test]
fn a_new_finding_in_an_untouched_file_restores_every_file() {
    let harness = repo("accept-elsewhere");
    let lint = |run: usize, path: &str, text: &str| {
        let mut found = unused(path, text);
        if run > 1 {
            found.extend(on_lines(path, text, ("ty", "bad-use"), |line| {
                line.starts_with("y = 1")
            }));
        }
        Some(found)
    };
    let (accepted, _) = harness.accept(&lint, Setup::default());
    let accepted = accepted.expect("accept");
    assert_eq!(
        accepted_and_left(&accepted),
        (0, vec![LeftReason::OtherFindings; 2])
    );
    assert_eq!(harness.source(A), UNUSED);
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
        let (accepted, _) = harness.accept(&lint, Setup::default());
        let accepted = accepted.expect("accept");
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
