#[cfg(test)]
#[cfg(unix)]
#[path = "watch_probe_tests.rs"]
mod probe_tests;
#[cfg(test)]
#[path = "watch_relaunch_tests.rs"]
mod relaunch_tests;
use crate::exec::{ActionTally, print_actions};
use core::cell::RefCell;
use core::time::Duration;
use std::io::Write;

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::exec::Env;
use dx_adopt::AdoptError;
use dx_exec_core::common::{check_stdout_write, report_dx_error};
use dx_output::{OutputMode, write_stderr};

use super::{from_adopt, pre_exec, summaries_suppressed};
use crate::exec;
use dx_adopt::watch::WatchSession;
use dx_error::DxError;
use dx_plan::args::{Command, Invocation};
use dx_plan::reports;
use dx_plan::resolve::QueryRunner;
use dx_plan::slots;
use dx_plan::slots::AfterFirstLine;
use dx_plan::slots::Phase;

use dx_plan::slots::Stop;

use dx_process_core::capture;

const WATCH_POLL: Duration = Duration::from_millis(100);

const POLL_HINT_AFTER: Duration = Duration::from_secs(30);

const POLL_HINT: &str = "no file events for 30s but git status changed; if saves are missed (network mount, container), try dx watch --poll";

const SEPARATOR: &str = "----------------------------------------";

const CLEAR_SCREEN: &str = "\x1b[2J\x1b[H";

struct QuietStretch<'a> {
    checked: bool,
    query: &'a dyn QueryRunner,
    since: Instant,
    status: Vec<u8>,
    workspace: &'a Path,
}

impl<'a> QuietStretch<'a> {
    fn begin(query: &'a dyn QueryRunner, workspace: &'a Path, now: Instant) -> Self {
        Self {
            checked: false,
            query,
            since: now,
            status: git_status(query, workspace),
            workspace,
        }
    }

    fn missed_save(&mut self, now: Instant) -> bool {
        if self.checked || now.duration_since(self.since) < POLL_HINT_AFTER {
            return false;
        }
        self.checked = true;
        git_status(self.query, self.workspace) != self.status
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Silent,
    Stderr,
    Stdout,
}

impl Progress {
    fn of(invocation: &Invocation) -> Self {
        if summaries_suppressed(invocation) {
            return Self::Silent;
        }
        let text = matches!(invocation.output, OutputMode::Text { quiet: _quiet });
        let report_on_stdout = invocation
            .reports
            .iter()
            .any(|report| report.destination == "-");
        if text && !report_on_stdout {
            Self::Stdout
        } else {
            Self::Stderr
        }
    }

    fn say(self, out: &mut dyn Write, err: &mut dyn Write, line: &str) -> Result<(), i32> {
        match self {
            Self::Silent => Ok(()),
            Self::Stdout => check_stdout_write(writeln!(out, "{line}")),
            Self::Stderr => {
                write_stderr(err, format_args!("{line}\n"));
                Ok(())
            }
        }
    }
}

struct Waiter<'a, F> {
    invocation: &'a Invocation,
    progress: Progress,
    session: &'a WatchSession,
    stop: &'a dyn Fn() -> Option<i32>,
    wait: &'a RefCell<F>,
}

type Change = Result<Vec<PathBuf>, AdoptError>;

struct Setup {
    iteration: Invocation,
    plan: String,
    progress: Progress,
    scope: String,
    session: WatchSession,
}

fn git_status(query: &dyn QueryRunner, workspace: &Path) -> Vec<u8> {
    let mut argv = vec![capture::git_program().to_string_lossy().into_owned()];
    argv.extend(["--no-optional-locks", "status", "--porcelain"].map(str::to_owned));
    match query.run_query(&argv, workspace) {
        Ok(result) if result.code == Some(0) => result.stdout,
        _ => Vec::new(),
    }
}

pub(crate) fn execute_watch(invocation: &Invocation, env: Env<'_>) -> i32 {
    watch(
        invocation,
        env,
        None,
        &dx_process_core::interrupted,
        WatchSession::wait,
    )
}

fn report_paths(iteration: &Invocation, workspace: &Path) -> Vec<PathBuf> {
    iteration
        .reports
        .iter()
        .filter(|report| report.destination != "-")
        .map(|report| reports::resolve_destination(workspace, &report.destination))
        .collect()
}

fn refuse(invocation: &Invocation, out: &mut dyn Write, err: &mut dyn Write, message: &str) -> i32 {
    pre_exec(invocation.output, out, err, message)
}

fn watch_failed(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    message: &str,
) -> i32 {
    report_dx_error(
        invocation.output,
        out,
        err,
        "watch_failed",
        &DxError::infra(message),
    )
}

fn stopped(progress: Progress, out: &mut dyn Write, err: &mut dyn Write, signo: i32) -> i32 {
    if let Err(exit) = progress.say(out, err, "stopped") {
        return exit;
    }
    dx_process::interrupted_code(signo)
}

fn wait_for_edit<F>(
    waiter: &Waiter<'_, F>,
    mut quiet: Option<QuietStretch<'_>>,
    mut change: Option<Result<Vec<PathBuf>, AdoptError>>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32>
where
    F: FnMut(&WatchSession, Duration) -> Result<Vec<PathBuf>, AdoptError>,
{
    let Waiter {
        invocation,
        progress,
        session,
        stop,
        wait,
    } = *waiter;

    loop {
        let paths = if let Some(pending) = change.take() {
            pending
        } else {
            if let Some(signo) = stop() {
                return Err(stopped(progress, out, err, signo));
            }
            if quiet
                .as_mut()
                .is_some_and(|stretch| stretch.missed_save(Instant::now()))
            {
                progress.say(&mut *out, &mut *err, POLL_HINT)?;
            }
            (wait.borrow_mut())(session, WATCH_POLL)
        };
        match paths {
            Ok(found) if found.is_empty() => {}
            Ok(found) => {
                progress.say(&mut *out, &mut *err, &changed_line(&found))?;
                break;
            }
            Err(error) => {
                return Err(watch_failed(invocation, out, err, &error.to_string()));
            }
        }
    }
    Ok(())
}

fn run_iteration(
    iteration: &Invocation,
    progress: Progress,
    env: Env<'_>,
    withdraw: &dyn Fn() -> bool,
) -> Result<i32, i32> {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        pid,
        nonce,
        out,
        mut err,
        ci,
        audit_today,
        proc_root,
        edit_commit_json,
        actions: _actions,
    } = env;
    let mut notices = Vec::new();
    let mut phase = Phase::new(iteration.command);
    if let Err(stop) = phase.need(
        slots::needs_slot(iteration.command),
        &mut *err,
        &mut notices,
    ) {
        return Err(match stop {
            Stop::Signal(signo) => stopped(progress, out, err, signo),
            busy @ Stop::Busy(_) => exec::slot_stop(iteration.output, out, err, busy),
        });
    }
    let held = phase.slot().map(|slot| slot.runner(runner));
    let mut iteration_out = AfterFirstLine::new(&mut *out, notices);
    let tally = ActionTally::default();
    let code = exec::execute_until(
        iteration,
        Env {
            workspace,
            runner: held
                .as_ref()
                .map_or(runner, |slot_runner| slot_runner as &dyn dx_process::Runner),
            query_runner,
            temp_dir,
            pid,
            nonce,
            out: &mut iteration_out,
            err: &mut err,
            ci,
            audit_today,
            actions: &tally,
            proc_root,
            edit_commit_json,
        },
        withdraw,
    );
    drop(phase);
    print_actions(iteration.output, &tally, &mut *err);
    Ok(code)
}

fn announce_round(
    progress: Progress,
    clear_screen: bool,
    round: u32,
    header: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Instant, i32> {
    if round > 1 {
        if clear_screen {
            check_stdout_write(write!(out, "{CLEAR_SCREEN}"))?;
        }
        progress.say(&mut *out, &mut *err, SEPARATOR)?;
    }
    let started = Instant::now();
    progress.say(out, err, header)?;
    Ok(started)
}

fn withdraw_requested(
    wait: &RefCell<impl FnMut(&WatchSession, Duration) -> Change>,
    session: &WatchSession,
    pending: &RefCell<Option<Change>>,
) -> bool {
    if pending.borrow().is_some() {
        return true;
    }
    match (wait.borrow_mut())(session, Duration::ZERO) {
        Ok(paths) if paths.is_empty() => false,
        change => {
            *pending.borrow_mut() = Some(change);
            true
        }
    }
}

fn start_session(
    invocation: &Invocation,
    workspace: &Path,
    iteration: &Invocation,
) -> Result<WatchSession, String> {
    WatchSession::start(
        workspace,
        &report_paths(iteration, workspace),
        invocation.poll,
    )
    .map_err(|error| error.to_string())
}

fn setup(
    invocation: &Invocation,
    workspace: &Path,
    ci: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Setup, i32> {
    let wrapped = invocation
        .targets
        .first()
        .map(String::as_str)
        .unwrap_or_default();
    let plan = match dx_adopt::plan_watch(wrapped, ci) {
        Ok(plan) => plan,
        Err(error) => {
            return Err(refuse(
                invocation,
                out,
                err,
                from_adopt("", &error).message(),
            ));
        }
    };
    let progress = Progress::of(invocation);
    let iteration = match build_iteration(invocation) {
        Ok(iteration) => iteration,
        Err(error) => return Err(refuse(invocation, out, err, error.message())),
    };
    let scope = scope_label(&iteration);
    let session = match start_session(invocation, workspace, &iteration) {
        Ok(session) => session,
        Err(error) => return Err(watch_failed(invocation, out, err, &error)),
    };
    Ok(Setup {
        iteration,
        plan,
        progress,
        scope,
        session,
    })
}
fn watch(
    invocation: &Invocation,
    env: Env<'_>,
    max_iterations: Option<u32>,
    stop: &dyn Fn() -> Option<i32>,
    wait_for_change: impl FnMut(&WatchSession, Duration) -> Result<Vec<PathBuf>, AdoptError>,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        pid,
        nonce,
        out,
        err,
        ci,
        audit_today,
        proc_root,
        edit_commit_json,
        actions: _actions,
    } = env;
    let Setup {
        iteration,
        plan,
        progress,
        scope,
        session,
    } = match setup(invocation, workspace, ci, out, err) {
        Ok(setup) => setup,
        Err(exit) => return exit,
    };
    let wait = RefCell::new(wait_for_change);
    let waiter = Waiter {
        invocation,
        progress,
        session: &session,
        stop,
        wait: &wait,
    };
    let clear_screen = progress != Progress::Silent && dx_output::stdout_is_terminal();
    let mut round = 0u32;
    loop {
        if let Some(signo) = stop() {
            return stopped(progress, out, err, signo);
        }
        round += 1;
        let started = match announce_round(
            progress,
            clear_screen,
            round,
            &format!("{plan} scope={scope} iteration={round}"),
            &mut *out,
            &mut *err,
        ) {
            Ok(started) => started,
            Err(exit) => return exit,
        };
        let pending = RefCell::new(None);
        let withdraw = || withdraw_requested(&wait, &session, &pending);
        let iteration_env = Env {
            workspace,
            runner,
            query_runner,
            temp_dir,
            pid,
            nonce,
            out: &mut *out,
            err: &mut *err,
            ci,
            audit_today,
            actions: &ActionTally::default(),
            proc_root,
            edit_commit_json,
        };
        let code = match run_iteration(&iteration, progress, iteration_env, &withdraw) {
            Ok(code) => code,
            Err(exit) => return exit,
        };
        if max_iterations == Some(round) {
            return code;
        }
        if let Some(signo) = stop() {
            return stopped(progress, out, err, signo);
        }
        let quiet = (!session.polling())
            .then(|| QuietStretch::begin(query_runner, workspace, Instant::now()));
        if let Err(exit) = progress.say(
            &mut *out,
            &mut *err,
            &verdict_line(round, code, started.elapsed(), round == 1),
        ) {
            return exit;
        }
        let change = pending.into_inner();
        if let Err(exit) = wait_for_edit(&waiter, quiet, change, &mut *out, &mut *err) {
            return exit;
        }
    }
}

fn build_iteration(invocation: &Invocation) -> Result<Invocation, DxError> {
    let wrapped = invocation
        .targets
        .first()
        .map(String::as_str)
        .unwrap_or_default();
    let Some(command) = Command::parse(wrapped) else {
        return Err(DxError::usage(format!("not watchable: {wrapped}")));
    };
    let mut iteration = invocation.clone();
    iteration.command = command;
    iteration.targets = invocation.targets.get(1..).unwrap_or_default().to_vec();
    Ok(iteration)
}

fn scope_label(iteration: &Invocation) -> String {
    if iteration.affected {
        return "--affected".to_owned();
    }
    if iteration.targets.is_empty() {
        return "//...".to_owned();
    }
    iteration.targets.join(" ")
}

fn verdict_line(round: u32, code: i32, elapsed: Duration, first: bool) -> String {
    let verdict = if code == 0i32 {
        "ok".to_owned()
    } else {
        format!("failed (exit {code})")
    };
    let hint = if first { " (Ctrl-C to stop)" } else { "" };
    format!(
        "iteration {round}: {verdict} in {:.1}s; watching{hint}",
        elapsed.as_secs_f64()
    )
}

fn changed_line(paths: &[PathBuf]) -> String {
    match paths {
        &[] => "changed".to_owned(),
        [only] => format!("changed {}", only.display()),
        &[ref first, ref rest @ ..] => {
            format!("changed {} (+{} more)", first.display(), rest.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::test_support::expect_args_contain;
    use crate::test_support;
    use alloc::sync::Arc;
    use core::cell::Cell;
    use core::sync::atomic::AtomicUsize;
    use core::sync::atomic::Ordering;
    use dx_adopt::watch::WatchSession;
    use dx_output::Threshold;
    use dx_plan::args;
    use dx_plan::slots;
    use dx_plan::slots::Gate;
    use dx_plan::slots::SLOT_ENV_VAR;
    use dx_process::ChildStatus;
    use serde_json::Value;
    use std::fs;
    use std::sync::mpsc;
    use std::thread;

    use crate::adopt::test_support::{
        NullQuery, Truncated, event_kinds, events_of_kind, invocation, json_events,
    };

    use alloc::collections::VecDeque;
    use core::cell::RefCell;
    use core::time::Duration;
    use dx_plan::args::OperationMode;
    use dx_plan::resolve::QueryResult;
    use std::io;
    use std::path::Path;
    const MINIMAL_TEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"><testcase name="passes" classname="c" time="0.1"/></testsuite></testsuites>"#;
    struct GitStatus {
        outputs: RefCell<VecDeque<&'static str>>,
    }

    impl GitStatus {
        fn new(outputs: &[&'static str]) -> Self {
            Self {
                outputs: RefCell::new(outputs.iter().copied().collect()),
            }
        }
    }

    impl QueryRunner for GitStatus {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let stdout = self.outputs.borrow_mut().pop_front().unwrap_or("");
            Ok(QueryResult {
                code: Some(0),
                stdout: stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            })
        }
    }

    struct CountingRunner {
        seen: RefCell<Vec<String>>,
    }

    impl dx_process::Runner for CountingRunner {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            self.seen.borrow_mut().push(argv.join(" "));
            if let Some(bep) = argv
                .iter()
                .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
            {
                passed_bep(bep, "//a:one");
            }
            Ok(ChildStatus::exited(0))
        }
    }

    struct Harness {
        _guard: dx_test_scratch::TempDir,
        ci: bool,
        err: Vec<u8>,
        out: Vec<u8>,
        seen: RefCell<Vec<String>>,
        temp_dir: PathBuf,
        workspace: PathBuf,
    }

    impl Harness {
        fn in_ci(mut self) -> Self {
            self.ci = true;
            self
        }

        fn new(name: &str) -> Self {
            let scratch = dx_test_scratch::scratch(name).unwrap();
            let root = scratch.path().to_path_buf();
            let temp_dir = root.join(".tmp");
            fs::create_dir_all(&temp_dir).expect("temp dir");
            Self {
                _guard: scratch,
                ci: false,
                err: Vec::new(),
                out: Vec::new(),
                seen: RefCell::new(Vec::new()),
                temp_dir,
                workspace: root,
            }
        }

        fn run(
            &mut self,
            words: &[&str],
            max_iterations: Option<u32>,
            wait: &mut dyn FnMut(&WatchSession) -> Result<Vec<PathBuf>, AdoptError>,
        ) -> i32 {
            self.run_until(words, max_iterations, &|| None, wait)
        }

        fn run_until(
            &mut self,
            words: &[&str],
            max_iterations: Option<u32>,
            stop: &dyn Fn() -> Option<i32>,
            wait: &mut dyn FnMut(&WatchSession) -> Result<Vec<PathBuf>, AdoptError>,
        ) -> i32 {
            let query = NullQuery;
            let runner = CountingRunner {
                seen: RefCell::new(Vec::new()),
            };
            let code = watch(
                &invocation(words),
                Env {
                    workspace: &self.workspace,
                    runner: &runner,
                    query_runner: &query,
                    temp_dir: &self.temp_dir,
                    pid: 1,
                    nonce: 1,
                    out: &mut self.out,
                    err: &mut self.err,
                    ci: self.ci,
                    audit_today: None,
                    actions: &ActionTally::default(),
                    proc_root: Path::new("/proc"),
                    edit_commit_json: None,
                },
                max_iterations,
                stop,
                |session, _| wait(session),
            );
            *self.seen.borrow_mut() = runner.seen.borrow().clone();
            code
        }

        fn run_with_truncated_out(&mut self, words: &[&str], max_iterations: Option<u32>) -> i32 {
            let query = NullQuery;
            let runner = CountingRunner {
                seen: RefCell::new(Vec::new()),
            };
            let mut out = Truncated::after_bytes(0);
            let mut err = Vec::new();
            watch(
                &invocation(words),
                Env {
                    workspace: &self.workspace,
                    runner: &runner,
                    query_runner: &query,
                    temp_dir: &self.temp_dir,
                    pid: 1,
                    nonce: 1,
                    out: &mut out,
                    err: &mut err,
                    ci: self.ci,
                    audit_today: None,
                    actions: &ActionTally::default(),
                    proc_root: Path::new("/proc"),
                    edit_commit_json: None,
                },
                max_iterations,
                &|| None,
                |_, _| Ok(Vec::new()),
            )
        }

        fn stderr(&self) -> String {
            String::from_utf8(self.err.clone()).expect("stderr")
        }

        fn stdout(&self) -> String {
            String::from_utf8(self.out.clone()).expect("stdout")
        }
    }

    struct AppRunner {
        events: RefCell<Vec<String>>,
        running: Cell<bool>,
    }

    impl AppRunner {
        fn new() -> Self {
            Self {
                events: RefCell::new(Vec::new()),
                running: Cell::new(false),
            }
        }
    }

    impl dx_process::Runner for AppRunner {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            self.events
                .borrow_mut()
                .push(format!("exit {}", argv.join(" ")));
            Ok(ChildStatus::exited(0))
        }

        fn run_withdrawable(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
            withdraw: &dyn Fn() -> bool,
        ) -> io::Result<Option<ChildStatus>> {
            if argv.iter().any(|arg| arg == "build") {
                self.events
                    .borrow_mut()
                    .push(format!("build {}", argv.join(" ")));
                return Ok(Some(ChildStatus::exited(0)));
            }
            if self.running.get() {
                return Err(io::Error::other("app instances overlap"));
            }
            self.running.set(true);
            self.events
                .borrow_mut()
                .push(format!("launch {}", argv.join(" ")));
            for _ in 0i32..50i32 {
                if withdraw() {
                    self.events.borrow_mut().push("withdrawn".to_owned());
                    self.running.set(false);
                    return Ok(None);
                }
            }
            self.events.borrow_mut().push("exited".to_owned());
            self.running.set(false);
            Ok(Some(ChildStatus::exited(0)))
        }
    }

    struct SlotProbe {
        busy: RefCell<Vec<(bool, bool)>>,
        dir: PathBuf,
        inner: CountingRunner,
    }

    impl dx_process::Runner for SlotProbe {
        fn run(
            &self,
            argv: &[String],
            cwd: &Path,
            env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            let marked = env.contains(&(SLOT_ENV_VAR, "1"));
            let busy = test_support::slot_busy(&self.dir, 1, marked);
            self.busy.borrow_mut().push((busy, marked));
            self.inner.run(argv, cwd, env)
        }
    }

    #[test]
    fn verdict_line_reports_exit_and_time() {
        let took = Duration::from_millis(4200);
        assert_eq!(
            verdict_line(1, 0, took, true),
            "iteration 1: ok in 4.2s; watching (Ctrl-C to stop)"
        );
        assert_eq!(
            verdict_line(3, 1, took, false),
            "iteration 3: failed (exit 1) in 4.2s; watching"
        );
    }

    #[test]
    fn later_rounds_clear_the_screen_only_when_asked() {
        let announce = |clear_screen: bool, round: u32| {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            announce_round(
                Progress::Stdout,
                clear_screen,
                round,
                "header",
                &mut out,
                &mut err,
            )
            .expect("announce");
            String::from_utf8(out).expect("utf-8")
        };
        assert_eq!(announce(true, 1), "header\n");
        assert_eq!(
            announce(true, 2),
            format!("{CLEAR_SCREEN}{SEPARATOR}\nheader\n")
        );
        assert_eq!(announce(false, 2), format!("{SEPARATOR}\nheader\n"));
    }

    #[test]
    fn quiet_stretch_hints_once_when_git_saw_a_save_the_watcher_missed() {
        let git = GitStatus::new(&["", " M src/main.rs\n"]);
        let start = Instant::now();
        let mut quiet = QuietStretch::begin(&git, Path::new("/ws"), start);
        assert!(
            !quiet.missed_save(start + Duration::from_secs(29)),
            "too early"
        );
        assert!(
            quiet.missed_save(start + Duration::from_secs(30)),
            "git saw the save"
        );
        assert!(
            !quiet.missed_save(start + Duration::from_secs(90)),
            "once per stretch"
        );
    }

    #[test]
    fn quiet_stretch_stays_silent_when_git_status_did_not_change() {
        let git = GitStatus::new(&[" M src/main.rs\n", " M src/main.rs\n"]);
        let start = Instant::now();
        let mut quiet = QuietStretch::begin(&git, Path::new("/ws"), start);
        assert!(!quiet.missed_save(start + Duration::from_secs(31)));
    }

    fn passed_bep(bep: &str, label: &str) {
        let xml = Path::new(bep).with_file_name("watch-test.xml");
        fs::write(&xml, MINIMAL_TEST_XML).expect("test.xml");
        let uri = format!("file://{}", xml.display());
        let lines = [
            serde_json::json!({
                "id": {"namedSet": {"id": "0"}},
                "namedSetOfFiles": {"files": []},
            }),
            serde_json::json!({
                "id": {"targetCompleted": {"label": label}},
                "completed": {
                    "success": true,
                    "outputGroup": [{"name": "dx_results", "fileSets": [{"id": "0"}]}],
                },
            }),
            serde_json::json!({
                "id": {"testResult": {"label": label}},
                "testResult": {
                    "status": "PASSED",
                    "testActionOutput": [{"name": "test.xml", "uri": uri}],
                },
            }),
            serde_json::json!({"id": {"buildMetrics": {}}, "lastMessage": true}),
        ];
        let text = lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        let bytes = dx_bep_testing::encode_stream(&text).expect("bep fixture");
        fs::write(bep, bytes).unwrap_or_else(|error| panic!("BEP {bep}: {error}"));
    }

    #[test]
    fn watch_preserves_the_wrapped_apply_mode() {
        for (words, verb, launches) in [
            (vec!["watch", "run", "//app:bin"], "run", 2),
            (vec!["watch", "build", "//app:bin"], "build", 1),
        ] {
            let mut harness = Harness::new("dx-watch-apply-");
            let code = harness.run(&words, Some(1), &mut |_| Ok(Vec::new()));
            assert_eq!(code, 0i32, "{words:?}: {}", harness.stderr());
            let seen = harness.seen.borrow();
            assert_eq!(seen.len(), launches, "{words:?}: {seen:?}");
            assert!(
                seen[0].contains(" build "),
                "{words:?} builds first: {seen:?}"
            );
            assert!(
                seen[launches - 1].contains(&format!(" {verb} ")),
                "{words:?} must reach bazel {verb}: {seen:?}"
            );
        }
    }

    #[test]
    fn watch_runs_the_wrapped_command_once_without_changes() {
        let mut harness = Harness::new("dx-watch-once-");
        let code = harness.run(
            &["watch", "test", "//..."],
            Some(1),
            &mut |_| Ok(Vec::new()),
        );
        assert_eq!(code, 0i32, "{}", harness.stderr());
        assert_eq!(harness.seen.borrow().len(), 1, "one wrapped run");
        assert!(
            harness.seen.borrow()[0].contains(" test "),
            "wraps test: {}",
            harness.seen.borrow()[0]
        );
        let stdout = harness.stdout();
        assert_eq!(
            stdout.lines().next(),
            Some("watch:test:debounce=200ms scope=//... iteration=1"),
            "scope excludes the wrapped command: {stdout}"
        );
        assert!(
            stdout.contains("Running test for //..."),
            "the wrapped command keeps its own output: {stdout}"
        );
    }

    #[test]
    fn watch_reruns_the_wrapped_command_after_every_change() {
        let mut harness = Harness::new("dx-watch-rerun-");
        let mut waits = 0i32;
        let code = harness.run(&["watch", "build", "//..."], None, &mut |_| {
            waits += 1i32;
            match waits {
                1i32 | 2i32 => Ok(vec![
                    PathBuf::from("cli/cli/src/lib.rs"),
                    PathBuf::from("cli/cli/src/main.rs"),
                ]),
                _ => Err(AdoptError::WatchFailed {
                    detail: "stop".to_owned(),
                }),
            }
        });
        assert_eq!(code, 3i32, "watch failures are infra");
        assert_eq!(harness.seen.borrow().len(), 3, "one run plus two reruns");
        let stdout = harness.stdout();
        assert!(stdout.contains("iteration=1"), "{stdout}");
        assert!(stdout.contains("iteration=3"), "{stdout}");
        assert!(
            stdout.contains("watching (Ctrl-C to stop)"),
            "announced once: {stdout}"
        );
        assert_eq!(
            stdout
                .lines()
                .filter(|line| line.starts_with("changed "))
                .count(),
            2,
            "one line per trigger: {stdout}"
        );
        assert!(
            stdout.contains("changed cli/cli/src/lib.rs (+1 more)"),
            "bursts stay one line: {stdout}"
        );
        assert!(
            harness.stderr().contains("watch_failed"),
            "{}",
            harness.stderr()
        );
    }

    #[test]
    fn watch_keeps_watching_while_nothing_changes() {
        let mut harness = Harness::new("dx-watch-idle-");
        let mut waits = 0i32;
        let code = harness.run(&["watch", "build", "//..."], None, &mut |_| {
            waits += 1i32;
            if waits < 3i32 {
                return Ok(Vec::new());
            }
            Err(AdoptError::WatchSpawn {
                detail: "stop".to_owned(),
            })
        });
        assert_eq!(code, 3i32);
        assert_eq!(harness.seen.borrow().len(), 1, "idle never reruns");
    }

    #[test]
    fn watch_quiet_drops_summaries_and_keeps_running() {
        let mut harness = Harness::new("dx-watch-quiet-");
        let code = harness.run(&["watch", "--quiet", "build", "//..."], None, &mut |_| {
            Err(AdoptError::WatchSpawn {
                detail: "stop".to_owned(),
            })
        });
        assert_eq!(code, 3i32);
        assert_eq!(harness.seen.borrow().len(), 1);
        assert!(harness.stdout().is_empty(), "{}", harness.stdout());
    }

    #[test]
    fn watch_refuses_unwatchable_commands_and_ci() {
        for words in [
            vec!["watch", "docs"],
            vec!["watch", "watch"],
            vec!["watch", "//nope"],
        ] {
            let mut harness = Harness::new("dx-watch-refuses-");
            let code = harness.run(&words, Some(1), &mut |_| Ok(Vec::new()));
            assert_eq!(code, 2i32, "{words:?}");
            assert!(
                harness.stderr().starts_with("dx: not watchable"),
                "{words:?}"
            );
            assert!(harness.seen.borrow().is_empty(), "{words:?}");
        }
        let mut harness = Harness::new("dx-watch-ci-").in_ci();
        let code = harness.run(&["watch", "build", "//..."], Some(1), &mut |_| {
            Ok(Vec::new())
        });
        assert_eq!(code, 2i32);
        assert!(
            harness.stderr().contains("refuses CI"),
            "{}",
            harness.stderr()
        );
        assert!(harness.seen.borrow().is_empty());
    }

    #[test]
    fn every_watchable_command_name_resolves_to_a_command() {
        for watchable in dx_adopt::WATCHABLE_COMMANDS {
            assert!(
                Command::parse(watchable).is_some(),
                "{watchable} must resolve or the wrap step cannot run it"
            );
        }
    }

    #[test]
    fn watch_broken_pipe_on_the_summary_returns_141() {
        for words in [
            vec!["watch", "build", "//..."],
            vec!["watch", "build", "//..."],
        ] {
            let mut harness = Harness::new("dx-watch-pipe-");
            assert_eq!(
                harness.run_with_truncated_out(&words, Some(1)),
                141i32,
                "{words:?}"
            );
        }
    }

    #[test]
    fn watch_quiet_never_writes_a_summary_so_no_pipe_can_break() {
        let mut harness = Harness::new("dx-watch-quiet-pipe-");
        assert_eq!(
            harness.run_with_truncated_out(&["watch", "--quiet", "build", "//..."], Some(1)),
            0i32
        );
    }

    #[test]
    fn watch_wraps_a_validated_quality_request() {
        let wrapped = invocation(&["watch", "lint", "//..."]);
        let mut iteration = wrapped.clone();
        iteration.command = Command::Lint;
        iteration.targets = vec!["//...".to_owned()];
        let request = iteration.quality_request().expect("validated request");
        assert_eq!(request.command, Command::Lint);
        assert_eq!(request.targets, vec!["//...".to_owned()]);
    }

    #[test]
    fn watch_iteration_writing_its_report_does_not_queue_another() {
        let scratch = dx_test_scratch::scratch("dx-watch-report-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let temp_scratch = dx_test_scratch::scratch("dx-watch-report-tmp-").unwrap();
        let temp_dir = temp_scratch.path().to_path_buf();
        fs::create_dir_all(workspace.join("src")).expect("src dir");
        let query = NullQuery;
        let runner = CountingRunner {
            seen: RefCell::new(Vec::new()),
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let first = RefCell::new(None);
        let code = watch(
            &invocation(&["watch", "test", "//a:one", "--report", "junit=out.xml"]),
            Env {
                workspace: &workspace,
                runner: &runner,
                query_runner: &query,
                temp_dir: &temp_dir,
                pid: 1,
                nonce: 1,
                out: &mut out,
                err: &mut err,
                ci: false,
                audit_today: None,
                actions: &ActionTally::default(),
                proc_root: Path::new("/proc"),
                edit_commit_json: None,
            },
            Some(2),
            &|| None,
            |session, _| {
                *first.borrow_mut() = Some(session.wait(Duration::from_secs(2))?);
                fs::write(workspace.join("src/main.rs"), "fn main() {}").expect("write src");
                session.wait(Duration::from_secs(10))
            },
        );
        assert_eq!(code, 0i32, "{}", String::from_utf8_lossy(&err));
        assert_eq!(first.borrow().as_deref(), Some(&[][..]));
        assert!(workspace.join("out.xml").exists());
        let stdout = String::from_utf8(out).expect("stdout");
        assert!(
            !stdout
                .lines()
                .any(|line| line.starts_with("changed ") && line.contains("out.xml")),
            "{stdout}"
        );
        assert!(stdout.contains("main.rs"), "{stdout}");
    }

    #[test]
    fn watch_reruns_when_a_change_lands_during_execution() {
        struct WritingRunner {
            seen: RefCell<Vec<String>>,
            workspace: PathBuf,
        }

        impl dx_process::Runner for WritingRunner {
            fn run(
                &self,
                argv: &[String],
                _cwd: &Path,
                _env: &[(&str, &str)],
            ) -> io::Result<ChildStatus> {
                self.seen.borrow_mut().push(argv.join(" "));
                fs::write(self.workspace.join("trigger.txt"), "edited")?;
                Ok(ChildStatus::exited(0))
            }
        }

        let scratch = dx_test_scratch::scratch("dx-watch-during-run-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let temp_scratch = dx_test_scratch::scratch("dx-watch-during-run-tmp-").unwrap();
        let temp_dir = temp_scratch.path().to_path_buf();
        let query = NullQuery;
        let runner = WritingRunner {
            seen: RefCell::new(Vec::new()),
            workspace: workspace.clone(),
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = watch(
            &invocation(&["watch", "build", "//..."]),
            Env {
                workspace: &workspace,
                runner: &runner,
                query_runner: &query,
                temp_dir: &temp_dir,
                pid: 1,
                nonce: 1,
                out: &mut out,
                err: &mut err,
                ci: false,
                audit_today: None,
                actions: &ActionTally::default(),
                proc_root: Path::new("/proc"),
                edit_commit_json: None,
            },
            Some(2),
            &|| None,
            |session, _| session.wait(Duration::from_secs(10)),
        );
        assert_eq!(
            code,
            0i32,
            "rerun succeeds: {}",
            String::from_utf8_lossy(&err)
        );
        assert_eq!(
            runner.seen.borrow().len(),
            2,
            "the mid-run edit must cause exactly one rerun"
        );
        let stdout = String::from_utf8(out).expect("stdout");
        assert!(stdout.contains("iteration=2"), "{stdout}");
        assert!(
            stdout.lines().any(|line| line.starts_with("changed ")),
            "{stdout}"
        );
    }

    #[test]
    fn watch_never_upgrades_a_wrapped_check_to_apply() {
        let check =
            build_iteration(&invocation(&["watch", "check", "//..."])).expect("wrapped fix");
        assert_eq!(check.command, Command::Check);
        assert_eq!(check.targets, vec!["//...".to_owned()]);
        assert_eq!(check.operation(), OperationMode::Check);
        assert!(!check.applies());
        let lint = build_iteration(&invocation(&["watch", "lint", "//..."])).expect("wrapped lint");
        assert_eq!(
            lint.quality_request().expect("quality").mode,
            OperationMode::Check
        );
        let applied = build_iteration(&invocation(&["watch", "--apply", "check", "//..."]))
            .expect("apply fix");
        assert_eq!(applied.operation(), OperationMode::Apply);
        assert!(applied.applies());
    }

    #[test]
    fn watch_forwards_profiles_only_to_commands_that_take_them() {
        let debug =
            build_iteration(&invocation(&["watch", "--debug", "build", "//..."])).expect("debug");
        assert!(debug.debug);
        assert!(!debug.release);
        assert_eq!(debug.targets, vec!["//...".to_owned()]);
        let release = build_iteration(&invocation(&[
            "watch",
            "--release",
            "run",
            "//app:bin",
            "--",
            "--hi",
        ]))
        .expect("release");
        assert!(release.release);
        assert_eq!(
            release.app_args(),
            ["--hi".to_owned()],
            "app args ride the cloned invocation"
        );
        assert!(
            release.raw_bazel_options().is_empty(),
            "{:?}",
            release.raw_bazel_options()
        );
        drop(args::parse(&["watch", "--debug", "lint", "//..."]).expect_err("expected an error"));
    }

    #[test]
    fn watch_parses_wrapped_options_like_the_wrapped_command() {
        let got_jobs = invocation(&["watch", "build", "//...", "--", "--jobs=4"]);
        assert_eq!(got_jobs.raw_bazel_options(), vec!["--jobs=4".to_owned()]);
        let got_apply = invocation(&["watch", "--apply", "check", "//app:bin"]);
        assert!(got_apply.apply);
        drop(
            args::parse(&["watch", "--apply", "run", "//app:bin"]).expect_err("expected an error"),
        );
        let got_fail_on =
            invocation(&["watch", "lint", "--fail-on=error", "--report=sarif=a.sarif"]);
        assert_eq!(got_fail_on.fail_on, Threshold::Error);
        assert_eq!(got_fail_on.reports.len(), 1);
        let got_verbose = invocation(&["watch", "-v", "test", "//..."]);
        assert!(got_verbose.verbose);
        drop(args::parse(&["watch", "--fail-on=error", "build"]).expect_err("expected an error"));
        drop(
            args::parse(&["watch", "--report=failures=a.json", "build"]).expect("expected success"),
        );
    }

    #[test]
    fn watch_iteration_carries_wrapped_flags_and_the_dash_payload() {
        let iteration = build_iteration(&invocation(&[
            "watch",
            "lint",
            "--fail-on=error",
            "--report=sarif=out.sarif",
            "//a:one",
            "--",
            "--jobs=4",
            "--apply",
        ]))
        .expect("lint iteration");
        assert_eq!(iteration.command, Command::Lint);
        assert_eq!(iteration.fail_on, Threshold::Error);
        assert_eq!(iteration.reports.len(), 1);
        assert_eq!(iteration.targets, vec!["//a:one".to_owned()]);
        assert_eq!(
            iteration.raw_bazel_options(),
            vec!["--jobs=4".to_owned(), "--apply".to_owned()]
        );
        assert!(!iteration.apply);
    }

    #[test]
    fn watch_iteration_carries_include_edits_and_affected() {
        let lint_iteration = build_iteration(&invocation(&[
            "watch",
            "lint",
            "--include-edits",
            "--output=json",
        ]))
        .expect("lint iteration");
        assert_eq!(lint_iteration.command, Command::Lint);
        assert!(lint_iteration.include_edits);
        assert_eq!(lint_iteration.output, OutputMode::Json);

        let test_iteration =
            build_iteration(&invocation(&["watch", "test", "--affected"])).expect("test iteration");
        assert_eq!(test_iteration.command, Command::Test);
        assert!(test_iteration.affected);
        assert!(
            test_iteration.targets.is_empty(),
            "{:?}",
            test_iteration.targets
        );
    }

    #[test]
    fn watch_iteration_carries_unsafe_fixes() {
        let iteration = build_iteration(&invocation(&["watch", "lint", "--apply", "--unsafe"]))
            .expect("lint iteration");
        assert!(iteration.apply);
        assert!(iteration.unsafe_fixes);
        assert!(iteration.quality_request().expect("quality").unsafe_fixes);
    }

    #[test]
    fn watch_scope_label_names_affected_bare_and_explicit_scopes() {
        let label = |words: &[&str]| scope_label(&build_iteration(&invocation(words)).unwrap());
        assert_eq!(label(&["watch", "test", "--affected"]), "--affected");
        assert_eq!(label(&["watch", "build"]), "//...");
        assert_eq!(
            label(&["watch", "build", "//a:one", "//b/..."]),
            "//a:one //b/..."
        );
    }

    #[test]
    fn watch_reaches_the_loop_with_affected() {
        let mut harness = Harness::new("dx-watch-affected-");
        harness.run(&["watch", "test", "--affected"], Some(1), &mut |_| {
            Ok(Vec::new())
        });
        let stdout = harness.stdout();
        assert_eq!(
            stdout.lines().next(),
            Some("watch:test:debounce=200ms scope=--affected iteration=1"),
            "{stdout}\n{}",
            harness.stderr()
        );
        assert!(
            !harness.stderr().contains("not watchable"),
            "{}",
            harness.stderr()
        );
        assert!(!stdout.contains("not watchable"), "{stdout}");
    }

    #[test]
    fn watch_reports_a_session_start_failure_without_running() {
        let missing = PathBuf::from("/tmp/dx-watch-missing-root-does-not-exist");
        let temp_dir = missing.join(".tmp");
        let query = NullQuery;
        let runner = CountingRunner {
            seen: RefCell::new(Vec::new()),
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = watch(
            &invocation(&["watch", "build", "//..."]),
            Env {
                workspace: &missing,
                runner: &runner,
                query_runner: &query,
                temp_dir: &temp_dir,
                pid: 1,
                nonce: 1,
                out: &mut out,
                err: &mut err,
                ci: false,
                audit_today: None,
                actions: &ActionTally::default(),
                proc_root: Path::new("/proc"),
                edit_commit_json: None,
            },
            Some(1),
            &|| None,
            |_, _| Ok(Vec::new()),
        );
        assert_eq!(code, 3i32);
        assert!(runner.seen.borrow().is_empty(), "nothing runs");
        assert!(
            String::from_utf8(err)
                .expect("stderr")
                .contains("watch_failed"),
            "{}",
            String::from_utf8(out).expect("stdout")
        );
    }

    fn stop_after(calls: u32, signo: i32) -> impl Fn() -> Option<i32> {
        let seen = Cell::new(0u32);
        move || {
            seen.set(seen.get() + 1);
            (seen.get() > calls).then_some(signo)
        }
    }

    #[test]
    fn watch_stops_after_the_running_iteration_when_interrupted() {
        let mut harness = Harness::new("dx-watch-stop-running-");
        let code = harness.run_until(
            &["watch", "build", "//..."],
            None,
            &stop_after(1, 2),
            &mut |_| panic!("no wait after the signal"),
        );
        assert_eq!(code, 130i32, "{}", harness.stderr());
        assert_eq!(harness.seen.borrow().len(), 1, "no new iteration starts");
        let stdout = harness.stdout();
        assert!(stdout.ends_with("stopped\n"), "{stdout}");
        assert!(!stdout.contains("watching"), "{stdout}");
    }

    #[test]
    fn watch_stops_while_idle_when_terminated() {
        let mut harness = Harness::new("dx-watch-stop-idle-");
        let mut waits = 0i32;
        let code = harness.run_until(
            &["watch", "build", "//..."],
            None,
            &stop_after(4, 15),
            &mut |_| {
                waits += 1i32;
                Ok(Vec::new())
            },
        );
        assert_eq!(code, 143i32);
        assert_eq!(waits, 2i32, "polls until the signal lands");
        assert_eq!(harness.seen.borrow().len(), 1);
        assert!(
            harness
                .stdout()
                .contains("watching (Ctrl-C to stop)\nstopped\n")
        );
    }

    #[test]
    fn watch_stops_before_the_first_iteration_when_already_interrupted() {
        let mut harness = Harness::new("dx-watch-stop-early-");
        let code = harness.run_until(
            &["watch", "--quiet", "build", "//..."],
            None,
            &|| Some(2i32),
            &mut |_| panic!("no wait"),
        );
        assert_eq!(code, 130i32);
        assert!(harness.seen.borrow().is_empty(), "nothing launches");
        assert!(harness.stdout().is_empty(), "{}", harness.stdout());
    }

    #[test]
    fn watch_json_leaves_stdout_to_each_iteration_event_stream() {
        for words in [
            vec!["watch", "build", "//a:one", "--output=json"],
            vec!["watch", "build", "//a:one", "-o", "json"],
        ] {
            let mut harness = Harness::new("dx-watch-json-");
            let mut waits = 0i32;
            let code = harness.run(&words, None, &mut |_| {
                waits += 1i32;
                match waits {
                    1i32 => Ok(vec![PathBuf::from("/ws/src/lib.rs")]),
                    _ => Err(AdoptError::WatchFailed {
                        detail: "stop".to_owned(),
                    }),
                }
            });
            assert_eq!(code, 3i32, "{words:?}");
            let stdout = harness.stdout();
            let events = json_events(&stdout);
            let kinds = event_kinds(&events);
            assert_eq!(
                kinds
                    .iter()
                    .filter(|kind| **kind == "command_started")
                    .count(),
                2,
                "{words:?}: {stdout}"
            );
            let finished = events_of_kind(&events, "command_finished");
            assert_eq!(
                finished.len(),
                3,
                "two iterations plus the failure: {stdout}"
            );
            assert_eq!(finished[0]["exit_code"], 0i32, "{stdout}");
            assert_eq!(finished[2]["exit_code"], 3i32, "{stdout}");
            assert_eq!(
                events_of_kind(&events, "error")
                    .last()
                    .map(|event| event["code"].clone()),
                Some(serde_json::json!("watch_failed")),
                "{stdout}"
            );
            let stderr = harness.stderr();
            assert!(
                stderr.contains("watch:build:debounce=200ms scope=//a:one iteration=1"),
                "{stderr}"
            );
            assert!(stderr.contains("changed /ws/src/lib.rs"), "{stderr}");
            assert!(stderr.contains("iteration=2"), "{stderr}");
        }
    }

    #[test]
    fn watch_json_refusals_end_in_a_terminal_event() {
        let mut harness = Harness::new("dx-watch-json-refuse-");
        let code = harness.run(&["watch", "docs", "--output=json"], Some(1), &mut |_| {
            Ok(Vec::new())
        });
        assert_eq!(code, 2i32);
        let events = json_events(&harness.stdout());
        assert_eq!(event_kinds(&events), ["error", "command_finished"]);
        assert_eq!(events[0]["code"], "invalid_arguments");
        assert_eq!(events[1]["exit_code"], 2i32);
        let mut ci_harness = Harness::new("dx-watch-json-ci-").in_ci();
        let ci_code = ci_harness.run(&["watch", "build", "--output=json"], Some(1), &mut |_| {
            Ok(Vec::new())
        });
        assert_eq!(ci_code, 2i32);
        let ci_events = json_events(&ci_harness.stdout());
        assert_eq!(event_kinds(&ci_events), ["error", "command_finished"]);
        assert!(ci_harness.seen.borrow().is_empty());
    }

    #[test]
    fn watch_progress_leaves_stdout_to_machine_output() {
        for (words, want) in [
            (vec!["watch", "build"], Progress::Stdout),
            (vec!["watch", "--quiet", "build"], Progress::Silent),
            (vec!["watch", "build", "--output=json"], Progress::Stderr),
            (vec!["watch", "lint", "--diff"], Progress::Stderr),
            (vec!["watch", "lint", "--diff"], Progress::Stderr),
            (vec!["watch", "test", "--report=junit=-"], Progress::Stderr),
            (
                vec!["watch", "test", "--report=junit=out.xml"],
                Progress::Stdout,
            ),
        ] {
            assert!(Progress::of(&invocation(&words)) == want, "{words:?}");
        }
    }

    #[test]
    fn watch_diff_writes_each_iteration_patch_and_nothing_else_on_stdout() {
        use crate::exec::test_support::Harness as ExecHarness;
        let mut harness = ExecHarness::new("watch-diff");
        harness.write_source("src/a.py", "x = 1\n");
        harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(
                vec![ExecHarness::diagnostic("unused", true)],
                vec![harness.replacement(b"y")],
            ),
        );
        let runner = harness.runner();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut waits = 0i32;
        let code = watch(
            &invocation(&["watch", "lint", "--diff"]),
            harness.env(&runner, &mut out, &mut err),
            None,
            &|| None,
            |_, _| {
                waits += 1i32;
                match waits {
                    1i32 => Ok(vec![PathBuf::from("/ws/src/a.py")]),
                    _ => Err(AdoptError::WatchFailed {
                        detail: "stop".to_owned(),
                    }),
                }
            },
        );
        assert_eq!(code, 3i32);
        let stdout = String::from_utf8(out).expect("stdout");
        let stderr = String::from_utf8(err).expect("stderr");
        assert_eq!(
            stdout.matches("--- a/src/a.py").count(),
            2,
            "one patch per iteration: {stdout}\n{stderr}"
        );
        assert!(!stdout.contains("watch:"), "{stdout}");
        assert!(!stdout.contains("changed "), "{stdout}");
        assert!(stderr.contains("watch:lint:debounce=200ms"), "{stderr}");
        assert!(stderr.contains("iteration=2"), "{stderr}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"x = 1\n",
            "a diff watch never writes"
        );
    }

    fn run_app_watch(
        words: &[&str],
        runner: &AppRunner,
        wait: impl FnMut(&WatchSession, Duration) -> Result<Vec<PathBuf>, AdoptError>,
    ) -> (i32, String, String) {
        let scratch = dx_test_scratch::scratch("dx-watch-run-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let temp_dir = workspace.join(".tmp");
        fs::create_dir_all(&temp_dir).expect("temp dir");
        let query = NullQuery;
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = watch(
            &invocation(words),
            Env {
                workspace: &workspace,
                runner,
                query_runner: &query,
                temp_dir: &temp_dir,
                pid: 1,
                nonce: 1,
                out: &mut out,
                err: &mut err,
                ci: false,
                audit_today: None,
                actions: &ActionTally::default(),
                proc_root: Path::new("/proc"),
                edit_commit_json: None,
            },
            None,
            &|| None,
            wait,
        );
        (
            code,
            String::from_utf8(out).expect("stdout"),
            String::from_utf8(err).expect("stderr"),
        )
    }

    #[test]
    fn watch_run_stops_the_running_app_before_launching_its_replacement() {
        let runner = AppRunner::new();
        let mut polls = 0i32;
        let (code, stdout, stderr) = run_app_watch(
            &["watch", "run", "//app:bin", "--", "--help"],
            &runner,
            |_, timeout| {
                assert_eq!(
                    timeout,
                    Duration::ZERO,
                    "a running app is polled, not awaited"
                );
                polls += 1i32;
                match polls {
                    3i32 => Ok(vec![PathBuf::from("/ws/src/main.rs")]),
                    6i32 => Err(AdoptError::WatchFailed {
                        detail: "stop".to_owned(),
                    }),
                    _ => Ok(Vec::new()),
                }
            },
        );
        assert_eq!(code, 3i32, "{stderr}");
        assert!(stderr.contains("watch_failed"), "{stderr}");
        let events = runner.events.borrow();
        assert_eq!(
            events
                .iter()
                .map(|event| event.split(' ').next().unwrap_or_default())
                .collect::<Vec<_>>(),
            [
                "build",
                "launch",
                "withdrawn",
                "build",
                "launch",
                "withdrawn"
            ],
            "{events:?}"
        );
        let launch: Vec<&str> = events[1].split(' ').collect();
        expect_args_contain(&launch, &["run", "--config=dx_build_dev"]);
        assert!(
            events[1].ends_with(" //app:bin -- --help"),
            "the -- payload reaches the app unchanged: {}",
            events[1]
        );
        assert!(!events[0].contains("--help"), "{}", events[0]);
        assert_eq!(events[1], events[4], "the replacement runs the same argv");
        let lines: Vec<&str> = stdout
            .lines()
            .filter(|line| !line.starts_with("iteration "))
            .collect();
        assert_eq!(
            lines,
            [
                "watch:run:debounce=200ms scope=//app:bin iteration=1",
                "changed /ws/src/main.rs",
                SEPARATOR,
                "watch:run:debounce=200ms scope=//app:bin iteration=2",
            ],
            "{stdout}"
        );
    }

    #[test]
    fn watch_run_waits_for_a_change_after_the_app_exits_on_its_own() {
        let runner = AppRunner::new();
        let mut calls = Vec::new();
        let (code, stdout, _) =
            run_app_watch(&["watch", "run", "//app:bin"], &runner, |_, timeout| {
                calls.push(timeout);
                if timeout == Duration::ZERO {
                    return Ok(Vec::new());
                }
                Err(AdoptError::WatchFailed {
                    detail: "stop".to_owned(),
                })
            });
        assert_eq!(code, 3i32);
        assert_eq!(
            runner.events.borrow().last().map(String::as_str),
            Some("exited")
        );
        assert_eq!(calls.last(), Some(&WATCH_POLL), "idle waits block");
        assert!(stdout.contains("watching (Ctrl-C to stop)"), "{stdout}");
    }

    #[test]
    fn watch_run_json_ends_each_replaced_iteration_in_command_finished() {
        let runner = AppRunner::new();
        let mut polls = 0i32;
        let (code, stdout, stderr) = run_app_watch(
            &["watch", "run", "//app:bin", "--output=json"],
            &runner,
            |_, _| {
                polls += 1i32;
                match polls {
                    2i32 => Ok(vec![PathBuf::from("/ws/src/main.rs")]),
                    4i32 => Err(AdoptError::WatchFailed {
                        detail: "stop".to_owned(),
                    }),
                    _ => Ok(Vec::new()),
                }
            },
        );
        assert_eq!(code, 3i32);
        let events = json_events(&stdout);
        assert_eq!(
            event_kinds(&events)
                .iter()
                .filter(|kind| **kind == "command_started")
                .count(),
            2,
            "{stdout}"
        );
        let finished = events_of_kind(&events, "command_finished");
        assert_eq!(finished.len(), 3, "{stdout}");
        assert_eq!(finished[0]["exit_code"], 143i32, "{stdout}");
        assert_eq!(finished[1]["exit_code"], 143i32, "{stdout}");
        assert_eq!(finished[2]["exit_code"], 3i32, "{stdout}");
        assert!(stderr.contains("changed /ws/src/main.rs"), "{stderr}");
    }

    #[test]
    fn watch_finite_commands_never_withdraw_the_running_command() {
        let runner = AppRunner::new();
        let mut waits = Vec::new();
        let (code, _, _) = run_app_watch(&["watch", "build", "//..."], &runner, |_, timeout| {
            waits.push(timeout);
            Err(AdoptError::WatchFailed {
                detail: "stop".to_owned(),
            })
        });
        assert_eq!(code, 3i32);
        assert_eq!(waits, [WATCH_POLL], "build is never polled mid-run");
        let events = runner.events.borrow();
        assert_eq!(events.len(), 1, "{events:?}");
        assert!(events[0].starts_with("exit "), "{events:?}");
    }

    fn slot_watch(
        dir: &Path,
        words: &[&str],
        max_iterations: Option<u32>,
        wait_for_change: impl FnMut(&WatchSession, Duration) -> Result<Vec<PathBuf>, AdoptError>,
    ) -> (i32, Vec<(bool, bool)>, String) {
        let gate = Gate::new(dir.to_path_buf(), 1, "watch-tree".to_owned(), false);
        slot_watch_through(gate, dir, words, max_iterations, wait_for_change)
    }

    fn slot_watch_through(
        gate: Gate,
        dir: &Path,
        words: &[&str],
        max_iterations: Option<u32>,
        wait_for_change: impl FnMut(&WatchSession, Duration) -> Result<Vec<PathBuf>, AdoptError>,
    ) -> (i32, Vec<(bool, bool)>, String) {
        let harness = Harness::new("dx-watch-slot-");
        let runner = SlotProbe {
            busy: RefCell::new(Vec::new()),
            dir: dir.to_path_buf(),
            inner: CountingRunner {
                seen: RefCell::new(Vec::new()),
            },
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = slots::with_gate(Some(gate), || {
            watch(
                &invocation(words),
                Env {
                    workspace: &harness.workspace,
                    runner: &runner,
                    query_runner: &NullQuery,
                    temp_dir: &harness.temp_dir,
                    pid: 1,
                    nonce: 1,
                    out: &mut out,
                    err: &mut err,
                    ci: false,
                    audit_today: None,
                    actions: &ActionTally::default(),
                    proc_root: Path::new("/proc"),
                    edit_commit_json: None,
                },
                max_iterations,
                &|| None,
                wait_for_change,
            )
        });
        let busy = runner.busy.into_inner();
        (code, busy, String::from_utf8(err).expect("stderr"))
    }

    #[test]
    fn watch_holds_a_slot_per_iteration_and_none_while_idle() {
        let scratch = dx_test_scratch::scratch("dx-watch-slot-idle-").unwrap();
        let dir = scratch.path().join("slots");
        let idle_checks = Cell::new(0i32);
        let (code, busy, err) = slot_watch(
            &dir,
            &["watch", "build", "//a:one"],
            Some(2),
            |_, timeout| {
                if timeout > Duration::ZERO {
                    assert!(
                        test_support::slot_settles_free(&dir, 1),
                        "watch holds a slot while idle"
                    );
                    idle_checks.set(idle_checks.get() + 1i32);
                }
                Ok(vec![PathBuf::from("/ws/a.rs")])
            },
        );
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(
            busy,
            [(true, true), (true, true)],
            "each iteration builds under a slot its Bazel child sees"
        );
        assert_eq!(idle_checks.get(), 1i32);
        assert!(test_support::slot_settles_free(&dir, 1));
    }

    #[test]
    fn each_watch_iteration_reclaims() {
        let scratch = dx_test_scratch::scratch("dx-watch-slot-reclaim-").unwrap();
        let dir = scratch.path().join("slots");
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let gate =
            Gate::new(dir.clone(), 1, "watch-tree".to_owned(), false).reclaiming(move || {
                counter.fetch_add(1, Ordering::SeqCst);
                Some("low disk: reclaimed".to_owned())
            });
        let (code, busy, err) = slot_watch_through(
            gate,
            &dir,
            &["watch", "build", "//a:one"],
            Some(2),
            |_, _| Ok(vec![PathBuf::from("/ws/a.rs")]),
        );
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(busy.len(), 2);
        assert_eq!(calls.load(Ordering::SeqCst), 2, "one reclaim per iteration");
        assert_eq!(err.matches("dx: low disk: reclaimed\n").count(), 2, "{err}");
    }

    #[test]
    fn watch_iteration_waits_for_a_taken_slot() {
        let scratch = dx_test_scratch::scratch("dx-watch-slot-wait-").unwrap();
        let dir = scratch.path().join("slots");
        let held = slots::acquire(&dir, 1, "tree-a", &mut |_| {}).expect("hold");
        let (blocked, waiting) = mpsc::channel();
        let releaser = thread::spawn(move || {
            waiting
                .recv_timeout(Duration::from_secs(30))
                .expect("the watch iteration waits for the slot");
            drop(held);
            waiting
        });
        let gate =
            Gate::new(dir.clone(), 1, "watch-tree".to_owned(), false).reaping(move |_, _| {
                blocked.send(()).expect("the releaser is listening");
                0
            });
        let (code, busy, err) = slot_watch_through(
            gate,
            &dir,
            &["watch", "build", "//a:one"],
            Some(1),
            |_, _| Ok(Vec::new()),
        );
        releaser.join().expect("join");
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(busy, [(true, true)]);
        assert_eq!(
            err.matches("dx: waiting for a build slot (held by tree-a)")
                .count(),
            1,
            "{err}"
        );
    }

    #[test]
    fn watch_stops_with_slots_busy_when_the_wait_limit_runs_out() {
        let scratch = dx_test_scratch::scratch("dx-watch-slot-busy-").unwrap();
        let dir = scratch.path().join("slots");
        let _held = slots::acquire(&dir, 1, "tree-a", &mut |_| {}).expect("hold");
        let gate = Gate::new(dir.clone(), 1, "watch-tree".to_owned(), false)
            .waiting_at_most(Some(Duration::ZERO));
        let (code, busy, err) = slot_watch_through(
            gate,
            &dir,
            &["watch", "build", "//a:one"],
            Some(1),
            |_, _| Ok(Vec::new()),
        );
        assert_eq!(code, 1i32, "{err}");
        assert!(busy.is_empty(), "no Bazel run without a slot");
        assert!(err.contains("slots_busy"), "{err}");
        assert!(err.contains("tree-a"), "{err}");
    }
}
