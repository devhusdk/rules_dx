mod test_support;

use core::cell::{Cell, RefCell};
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, Runner};
use dx_process_core::{interrupted, lifecycle, record_interrupt};
use dx_test_wait::{time_left, within};
use serde_json::Value;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::UNIX_EPOCH;
use std::{fs, io};
use test_support::*;

static SIGNAL: Mutex<()> = Mutex::new(());

struct StoppedDuringBuild<R> {
    inner: R,
    late: RefCell<Vec<Vec<String>>>,
    stop: fn(),
}

impl<R: Runner> Runner for StoppedDuringBuild<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if interrupted().is_some() {
            self.late.borrow_mut().push(argv.to_vec());
            return Ok(ChildStatus::signalled(None));
        }
        let status = self.inner.run(argv, cwd, env)?;
        if builds_checks(argv) {
            (self.stop)();
            return Ok(ChildStatus::signalled(None));
        }
        Ok(status)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

struct StoppedQueries<'inner>(&'inner dyn QueryRunner);

impl QueryRunner for StoppedQueries<'_> {
    fn inner(&self) -> Option<&dyn QueryRunner> {
        Some(self.0)
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        refused().map_or_else(|| self.0.run_info(argv, cwd), Ok)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        refused().map_or_else(|| self.0.run_query(argv, cwd), Ok)
    }
}

fn refused() -> Option<QueryResult> {
    interrupted().map(|_| QueryResult {
        code: None,
        stderr: Vec::new(),
        stdout: Vec::new(),
    })
}

fn cancel() {
    record_interrupt(2);
}

fn pass_deadline() {
    lifecycle::stop_at(UNIX_EPOCH, || {});
    within("the stop at the deadline", time_left(), || {
        while interrupted().is_none() {
            thread::yield_now();
        }
    })
    .expect("stop");
}

fn expect_stopped(name: &str, stop: fn(), phases: &[&str], findings: &[&str]) {
    let (harness, events): (Harness, _) = mixed_findings(name, true);
    let runner = StoppedDuringBuild {
        inner: CheckRunner {
            inner: harness.runner(),
            events,
            builds: RefCell::new(Vec::new()),
        },
        late: RefCell::new(Vec::new()),
        stop,
    };
    let queries = StoppedQueries(&harness.query);
    let invocation = umbrella_invocation(&harness, &["check", "//...", "--output=json"]);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut env = harness.env(&runner, &mut out, &mut err);
    env.query_runner = &queries;
    let code = Dx::execute(&invocation, env);
    let out = String::from_utf8(out).expect("stdout");
    assert_eq!(code, 130i32, "{out}");
    assert_eq!(
        runner.late.take(),
        Vec::<Vec<String>>::new(),
        "nothing starts after the stop"
    );
    let reported = json_events(&out);
    let texts = |kind: &str, field: &str| -> Vec<String> {
        events_of_kind(&reported, kind)
            .iter()
            .map(|event| event[field].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let finished = reported.last().expect("last event");
    assert_eq!(finished["results_complete"], Value::Bool(false), "{out}");
    assert_eq!(texts("phase_finished", "phase"), phases, "{out}");
    assert_eq!(texts("diagnostic", "message"), findings, "{out}");
}

#[test]
fn a_deadline_keeps_the_finished_findings_and_a_cancel_ends_the_run() {
    let _alone = SIGNAL.lock().unwrap_or_else(PoisonError::into_inner);
    record_interrupt(0);
    expect_stopped("stop-cancel", cancel, &["generate", "format"], &[]);

    record_interrupt(0);
    expect_stopped(
        "stop-deadline",
        pass_deadline,
        &["generate", "format", "lint", "typecheck", "test"],
        &["format finding", "lint finding"],
    );
}

struct StoppedSecondBuild<R> {
    builds: Cell<usize>,
    inner: R,
}

impl<R: Runner> Runner for StoppedSecondBuild<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if builds_checks(argv) {
            self.builds.set(self.builds.get() + 1);
            if self.builds.get() == 2 {
                record_interrupt(2);
                return Ok(ChildStatus::signalled(None));
            }
        }
        self.inner.run(argv, cwd, env)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

#[test]
fn a_stop_while_the_build_checks_the_lint_fixes_puts_every_file_back() {
    let _alone = SIGNAL.lock().unwrap_or_else(PoisonError::into_inner);
    record_interrupt(0);
    let harness: Harness = Harness::two_file_replacements("stop-lint-fixes");
    let paths = ["src/a.py", "src/b.py"];
    let read = || paths.map(|path| fs::read(harness.workspace.join(path)).expect("source"));
    let original = read();
    let runner = StoppedSecondBuild {
        builds: Cell::new(0),
        inner: harness.runner(),
    };
    let inv = invocation(&["lint", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    record_interrupt(0);
    assert_eq!(code, 130i32, "{out}{err}");
    assert_eq!(runner.builds.get(), 2, "{out}{err}");
    assert_eq!(read(), original);
    assert_eq!(
        change_effects(&out),
        paths.map(|path| refused_change(path, "incomplete_collection"))
    );
}
