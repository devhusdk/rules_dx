use super::{Consumer, JSON_MODES, Outcome, assert_terminal_failure, with_mode};
use crate::test_support::{closed_pipe, hang_up};
use alloc::sync::Arc;
use core::time::Duration;
use dx_os_sys::process;
use dx_os_sys::process::{SIGINT, SIGKILL, SIGTERM};
use dx_testing::{CommandExt as _, Drain};
use std::fs::{self, File};
use std::io;
use std::io::{BufRead as _, BufReader};
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;

fn run_cancelled(consumer: &Consumer, args: &[&str], env: &[(&str, &str)], signo: i32) -> Outcome {
    let child = consumer
        .command(args, env, true)
        .env("FAKE_CANCEL", signo.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("dx starts");
    let pgid = i32::try_from(child.id()).expect("pid fits i32");
    let output = child.wait_with_output().expect("dx stops");
    drop(process::signal(pgid.saturating_neg(), SIGKILL));
    let outcome = Outcome {
        bazel: consumer.bazel_calls(),
        err: String::from_utf8_lossy(&output.stderr).into_owned(),
        out: String::from_utf8(output.stdout).expect("stdout"),
        status: output.status,
    };
    assert!(
        consumer.base.join("bazel.log.started").exists(),
        "bazel never started: {}",
        outcome.context()
    );
    outcome
}

fn run_closed_stdout(consumer: &Consumer, args: &[&str], env: &[(&str, &str)]) -> Outcome {
    let mut child = consumer
        .command(args, env, true)
        .stdout(Stdio::from(closed_pipe()))
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("dx starts");
    let stderr = Drain::start(child.stderr.take().expect("piped stderr"));
    let pgid = i32::try_from(child.id()).expect("pid fits i32");
    let status = dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits");
    drop(process::signal(pgid.saturating_neg(), SIGKILL));
    Outcome {
        bazel: consumer.bazel_calls(),
        err: stderr.text(),
        out: String::new(),
        status,
    }
}

fn run_hung_up_after(
    consumer: &Consumer,
    args: &[&str],
    env: &[(&str, &str)],
    marker: &str,
) -> Outcome {
    let started = consumer.base.join("bazel.log.started");
    let (reader, writer) = io::pipe().expect("pipe");
    let probe = Arc::new(Mutex::new(Some(writer.try_clone().expect("probe writer"))));
    let mut child = consumer
        .command(args, env, true)
        .stdout(Stdio::from(writer))
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("dx starts");
    let stderr = Drain::start(child.stderr.take().expect("piped stderr"));
    let pgid = i32::try_from(child.id()).expect("pid fits i32");
    let (done, watchdog) = mpsc::channel::<()>();
    drop(thread::spawn(move || {
        if watchdog.recv_timeout(Duration::from_secs(90)) == Err(RecvTimeoutError::Timeout) {
            drop(process::signal(pgid.saturating_neg(), SIGKILL));
        }
    }));
    // Why: the probe copy of the write end keeps stdout open, so it is dropped once dx and its group are gone and an early exit reads as EOF.
    let held = Arc::clone(&probe);
    let (exited, exit) = mpsc::channel();
    drop(thread::spawn(move || {
        let status = child.wait();
        drop(process::signal(pgid.saturating_neg(), SIGKILL));
        drop(held.lock().unwrap_or_else(PoisonError::into_inner).take());
        exited.send(status).unwrap_or_default();
    }));
    let mut lines = BufReader::new(reader);
    let mut seen = String::new();
    loop {
        let mut line = String::new();
        let read = lines.read_line(&mut line).expect("read stdout");
        assert!(
            read > 0,
            "stdout ended before {marker}:\n{seen}\nstderr:\n{}",
            stderr.text()
        );
        seen.push_str(&line);
        if line.contains(marker) {
            break;
        }
    }
    let reached = dx_test_wait::path_appears(&started, Duration::from_secs(20));
    assert!(reached.is_ok(), "bazel never reached the gate: {reached:?}");
    let still_open = probe.lock().unwrap_or_else(PoisonError::into_inner).take();
    match still_open {
        Some(probe_end) => hang_up(lines.into_inner(), &probe_end),
        None => drop(lines),
    }
    fs::write(consumer.base.join("bazel.log.gate"), "").expect("gate");
    let status = exit.recv().expect("dx waited").expect("dx stops");
    done.send(()).unwrap_or_default();
    Outcome {
        bazel: consumer.bazel_calls(),
        err: stderr.text(),
        out: seen,
        status,
    }
}

#[test]
fn a_deleted_working_directory_is_named_before_any_bazel_call() {
    let consumer = Consumer::new();
    let gone = consumer.workspace().join("gone");
    for (flags, env) in JSON_MODES {
        fs::create_dir_all(&gone).expect("working directory");
        let dx = consumer.command(&with_mode(&["build", "//..."], flags), env, true);
        let output = Command::new("/bin/sh")
            .args(["-c", "/bin/rmdir \"$0\" && exec \"$@\""])
            .arg(&gone)
            .arg(dx.get_program())
            .args(dx.get_args())
            .env_clear()
            .envs(dx.get_envs().filter_map(|(key, value)| Some((key, value?))))
            .current_dir(&gone)
            .run_output()
            .expect("dx runs");
        let outcome = Outcome {
            bazel: consumer.bazel_calls(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
            out: String::from_utf8(output.stdout).expect("stdout"),
            status: output.status,
        };
        assert_terminal_failure(&outcome, "unreadable_working_directory", "input", 2);
        assert!(outcome.bazel.is_empty(), "{}", outcome.context());
    }
}

#[test]
fn cancellation_ends_without_a_failure_event() {
    let consumer = Consumer::new();
    for signo in [SIGINT, SIGTERM] {
        let outcome = run_cancelled(
            &consumer,
            &["build", "src/main.rs", "--output=json"],
            &[("FAKE_QUERY", "sleep")],
            signo,
        );
        let context = outcome.context();
        assert_eq!(outcome.status.signal(), Some(signo), "{context}");
        assert!(outcome.out.is_empty(), "{context}");
        assert!(!outcome.err.contains("dx: "), "{context}");
        assert!(!outcome.built(), "{context}");
        let outcome_3 = run_cancelled(
            &consumer,
            &["build", "//...", "--output=json"],
            &[("FAKE_BUILD", "sleep")],
            signo,
        );
        let context_3 = outcome_3.context();
        assert_eq!(outcome_3.status.signal(), Some(signo), "{context_3}");
        assert_eq!(outcome_3.kinds(), ["command_started"], "{context_3}");
    }
}

#[test]
fn a_stopped_test_run_claims_no_results() {
    let consumer = Consumer::new();
    let results = consumer.workspace().join(".cache/dx/results.json");
    fs::create_dir_all(results.parent().expect("parent")).expect("dx dir");
    for signo in [SIGINT, SIGTERM] {
        fs::create_dir_all(results.parent().expect("dir")).expect("dir");
        fs::write(&results, "stale").expect("stale results");
        let outcome = run_cancelled(
            &consumer,
            &["test", "//...", "--output=json"],
            &[("FAKE_BUILD", "sleep")],
            signo,
        );
        let context = outcome.context();
        assert_eq!(outcome.status.signal(), Some(signo), "{context}");
        assert_eq!(outcome.kinds(), ["command_started"], "{context}");
        assert!(
            outcome.bazel.iter().any(|line| line.contains(" test ")),
            "{context}"
        );
        assert!(!results.exists(), "{context}");
        let outcome_2 = run_cancelled(
            &consumer,
            &["test", "//..."],
            &[("FAKE_BUILD", "sleep")],
            signo,
        );
        let context_2 = outcome_2.context();
        assert_eq!(outcome_2.status.signal(), Some(signo), "{context_2}");
        assert!(!outcome_2.err.contains("passed"), "{context_2}");
    }
}

#[test]
fn a_closed_stdout_ends_a_failure_with_the_broken_pipe_exit() {
    let consumer = Consumer::new();
    for (flags, env) in JSON_MODES {
        let mut fail_env = env.to_vec();
        fail_env.push(("FAKE_QUERY", "fail"));
        for (args, query) in [
            (vec!["build", "src/main.rs"], true),
            (vec!["build", "no/such/path"], false),
        ] {
            let run_env = if query { fail_env.as_slice() } else { env };
            let outcome = run_closed_stdout(&consumer, &with_mode(&args, flags), run_env);
            assert_eq!(outcome.status.code(), Some(141i32), "{}", outcome.context());
            assert!(outcome.err.starts_with("dx: "), "{}", outcome.context());
            assert!(!outcome.built(), "{}", outcome.context());
        }
    }
}

#[test]
fn check_cancellation_stops_before_any_later_phase() {
    let consumer = Consumer::new();
    for signo in [SIGINT, SIGTERM] {
        let outcome = run_cancelled(
            &consumer,
            &["check", "//...", "--output=json"],
            &[("FAKE_BUILD", "sleep")],
            signo,
        );
        let context = outcome.context();
        assert_eq!(outcome.status.signal(), Some(signo), "{context}");
        assert_eq!(outcome.kinds(), ["command_started"], "{context}");
        let builds = outcome
            .bazel
            .iter()
            .filter(|line| line.contains(" build ") || line.contains(" run "))
            .count();
        assert_eq!(builds, 1, "{context}");
    }
}

fn builds_and_tests(outcome: &Outcome) -> usize {
    outcome
        .bazel
        .iter()
        .filter(|line| line.contains(" build ") || line.contains(" test "))
        .count()
}

#[test]
fn check_cancellation_during_the_shared_build_stops_before_any_later_phase() {
    let consumer = Consumer::new();
    let witness = consumer.stage_findings();
    for signo in [SIGINT, SIGTERM] {
        let outcome = run_cancelled(
            &consumer,
            &["check", "//...", "--output=json"],
            &[
                ("FAKE_BUILD", "findings"),
                ("FAKE_WITNESS", witness.as_str()),
                ("FAKE_GATE_AT", "1"),
            ],
            signo,
        );
        let context = outcome.context();
        assert_eq!(outcome.status.signal(), Some(signo), "{context}");
        assert!(
            outcome.out.contains("\"correlation\":\"check/generate\""),
            "{context}"
        );
        assert!(!outcome.out.contains("check/lint"), "{context}");
        assert!(!outcome.out.contains("check/typecheck"), "{context}");
        assert_eq!(builds_and_tests(&outcome), 1, "{context}");
    }
}

#[test]
fn check_with_a_stdout_closed_during_the_shared_build_ends_with_the_broken_pipe_exit() {
    let consumer = Consumer::new();
    let witness = consumer.stage_findings();
    let outcome = run_hung_up_after(
        &consumer,
        &["check", "//...", "--output=json"],
        &[
            ("FAKE_BUILD", "findings"),
            ("FAKE_WITNESS", witness.as_str()),
            ("FAKE_GATE_AT", "1"),
        ],
        "\"correlation\":\"check/generate\",\"event\":\"phase_finished\"",
    );
    let context = outcome.context();
    assert_eq!(outcome.status.code(), Some(141i32), "{context}");
    assert!(!outcome.out.contains("check/format"), "{context}");
    assert_eq!(builds_and_tests(&outcome), 1, "{context}");
}

#[test]
fn a_cancelled_dependency_edit_leaves_the_module_file_as_it_was() {
    for signo in [SIGINT, SIGTERM] {
        let consumer = Consumer::new();
        let module = consumer.workspace().join("MODULE.bazel");
        let outcome = run_cancelled(
            &consumer,
            &["add", "bazel:fmt", "11.0.2", "--apply"],
            &[("FAKE_BUILD", "sleep"), ("FAKE_VERBS", "graph")],
            signo,
        );
        assert_eq!(
            outcome.status.signal(),
            Some(signo),
            "{}",
            outcome.context()
        );
        assert_eq!(
            fs::read_to_string(&module).expect("module"),
            super::MODULE,
            "{}",
            outcome.context()
        );
    }
}

#[test]
fn a_dependency_edit_waits_for_the_command_that_is_writing() {
    let consumer = Consumer::new();
    let state = consumer.workspace().join(".cache/dx");
    fs::create_dir_all(&state).expect("state directory");
    let held = File::create(state.join("write.lock")).expect("lock file");
    held.lock().expect("lock");
    let mut child = consumer
        .command(&["add", "bazel:fmt", "11.0.2", "--apply"], &[], true)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut lines = BufReader::new(child.stderr.take().expect("stderr")).lines();
    let waited = lines
        .by_ref()
        .map(|line| line.expect("stderr line"))
        .any(|line| line.contains("waiting for another dx command"));
    let module = consumer.workspace().join("MODULE.bazel");
    let before = fs::read_to_string(&module).expect("module");
    let called = consumer.bazel_calls();
    drop(held);
    let rest = lines
        .map(|line| line.expect("stderr line"))
        .collect::<Vec<_>>();
    let status = child.wait().expect("wait");
    assert!(waited, "{rest:?}");
    assert_eq!(before, super::MODULE);
    assert!(called.is_empty(), "{called:?}");
    assert!(!consumer.bazel_calls().is_empty(), "{status:?} {rest:?}");
}
