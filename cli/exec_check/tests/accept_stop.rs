use core::cell::Cell;
use dx_adopt::SourceTree;
use dx_cli_testing::{CheckRunner, Cli, FakeRunner, builds_checks, umbrella_invocation};
use dx_exec_check::accept::{AcceptEnd, AcceptOptions, accept_existing};
use dx_exec_core::common::Env;
use dx_exec_quality::accept::LeftReason;
use dx_ignore_insert::{Form, Place};
use dx_plan::args::Invocation;
use dx_process::{ChildStatus, Runner};
use dx_process_core::record_interrupt;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io};

const SOURCE: &str = "src/a.py";

enum Check {}

impl Cli for Check {
    fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
        dx_exec_check::execute_umbrella(invocation, env)
    }

    fn source_tree(_invocation: &Invocation, workspace: &Path) -> SourceTree {
        SourceTree::settled(workspace)
    }
}

struct StoppedRerun {
    inner: CheckRunner<FakeRunner>,
    seen: Cell<Option<bool>>,
    source: PathBuf,
}

impl Runner for StoppedRerun {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if builds_checks(argv) && self.inner.builds.borrow().len() == 2 {
            let text = fs::read_to_string(&self.source)?;
            self.seen.set(Some(text.contains("lint: ignore")));
            record_interrupt(2);
            return Ok(ChildStatus::signalled(None));
        }
        Ok(status)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

#[test]
fn an_interrupted_rerun_restores_every_file() {
    let (harness, events) = dx_cli_testing::mixed_findings::<Check>("accept-stop", true);
    let source = harness.workspace.join(SOURCE);
    let original = fs::read(&source).expect("source");
    harness.query.script_checkout_git(0, "");
    harness.query.script_checkout_git(0, "src/a.py\0");
    let runner = StoppedRerun {
        inner: CheckRunner {
            builds: Vec::new().into(),
            events,
            inner: harness.runner(),
        },
        seen: Cell::new(None),
        source: source.clone(),
    };
    let form = Form::new(
        "lint-tool",
        "# lint: ignore[{rules}] {reason}",
        Place::LineEnd,
        &[],
    )
    .expect("form");
    let request = umbrella_invocation(&harness, &["check", "//test:corpus"])
        .umbrella_request()
        .expect("umbrella request");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let accepted = accept_existing(
        &request,
        &harness.env(&runner, &mut out, &mut err),
        AcceptOptions {
            diff_only: false,
            forms: &[form],
            reason: "accepted as existing by dx",
            write: &dx_atomic_fs::write_atomic,
        },
    )
    .expect("accept");
    assert_eq!(accepted.end, AcceptEnd::Stopped(2));
    assert_eq!(runner.seen.get(), Some(true), "the comment was written");
    assert_eq!(fs::read(&source).expect("source"), original);
    let left = &accepted.outcome.tools["lint-tool"].left;
    assert_ne!(left.as_slice(), []);
    assert!(left.iter().all(|left| left.reason == LeftReason::Unproven));
    assert!(accepted.outcome.changed.is_empty() && accepted.outcome.not_restored.is_empty());
}
