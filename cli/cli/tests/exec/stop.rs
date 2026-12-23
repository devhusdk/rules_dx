mod test_support;

use core::cell::RefCell;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, Runner};
use dx_process_core::{interrupted, lifecycle, record_interrupt};
use dx_test_wait::{time_left, within};
use serde_json::Value;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::thread;
use std::time::UNIX_EPOCH;
use test_support::*;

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
        if argv.iter().any(|arg| arg.starts_with("--aspects=")) {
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
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.0.free_disk_bytes(path)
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
    let (harness, aspects): (Harness, _) = mixed_findings(name, true);
    let runner = StoppedDuringBuild {
        inner: AspectRunner {
            inner: harness.runner(),
            events: aspects,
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
    let events = json_events(&out);
    let texts = |kind: &str, field: &str| -> Vec<String> {
        events_of_kind(&events, kind)
            .iter()
            .map(|event| event[field].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let finished = events.last().expect("last event");
    assert_eq!(finished["results_complete"], Value::Bool(false), "{out}");
    assert_eq!(texts("phase_finished", "phase"), phases, "{out}");
    assert_eq!(texts("diagnostic", "message"), findings, "{out}");
}

#[test]
fn a_deadline_keeps_the_finished_findings_and_a_cancel_ends_the_run() {
    expect_stopped("stop-cancel", cancel, &["generate", "format"], &[]);

    record_interrupt(0);
    expect_stopped(
        "stop-deadline",
        pass_deadline,
        &["generate", "format", "lint", "typecheck", "test"],
        &["format finding", "lint finding"],
    );
}
