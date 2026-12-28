use super::support::{
    STREAM_BUDGET, Sink, assert_cut_short, lock_and_marker, never, probe_argv, stop_once_exited,
    stop_when_armed, streamed, streamed_both, withdraw_when_armed,
};
use crate::lifecycle::{
    CleanupBudget, Exit, StreamGroup, StreamOutcome, StreamOutput, run_streamed, run_streamed_until,
};
#[cfg(unix)]
use core::sync::atomic::AtomicBool;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use dx_testing::assert_alive_lock_released as assert_released;
#[cfg(unix)]
use dx_testing::assert_still_held;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::mpsc;

fn settle_after_skipped_launch(scratch: &Path) {
    let done = scratch.join("sentinel.finished");
    let sink = Sink::default();
    let spec = streamed(
        scratch,
        probe_argv(&[&format!("--marker={}", done.display())]),
        &sink,
        StreamGroup::Owned,
    );
    let _: StreamOutcome = run_streamed(spec, STREAM_BUDGET, &never).expect("sentinel runs");
    assert!(done.exists(), "the sentinel probe never finished");
}

// Why: the drain limit under test also cuts off the copy of the child's own output, so the child stays until that output has arrived.
fn open_once_copied(sink: &Sink, expected: &[u8], gate: &Path) -> impl Fn() -> Option<i32> {
    move || {
        if !gate.exists() && sink.bytes() == expected {
            fs::write(gate, b"").expect("open the main gate");
        }
        None
    }
}

struct StalledSink {
    opened: mpsc::Receiver<()>,
    sink: Sink,
}

impl io::Write for StalledSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _closed = self.opened.recv();
        self.sink.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_slow_sink_gets_all_output_past_the_drain_limit() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-slow-sink");
    let marker = scratch.path().join("child.finished");
    let sink = Sink::default();
    let (open, opened) = mpsc::channel();
    let mut spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--stdout-text=last words",
            &format!("--marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    spec.stdout = StreamOutput::Forward(Box::new(StalledSink {
        opened,
        sink: sink.clone(),
    }));
    let polls = AtomicUsize::new(0);
    let stop = || {
        let past_the_limit = usize::try_from(
            STREAM_BUDGET.drain.as_millis() / Duration::from_millis(10).as_millis() * 4,
        )
        .expect("a poll count fits");
        if marker.exists() && polls.fetch_add(1, Ordering::SeqCst) == past_the_limit {
            open.send(()).expect("the sink is waiting");
        }
        None
    };
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("the run finishes"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_eq!(sink.bytes(), b"last words");
}

#[test]
fn streamed_stop_before_launch_never_spawns() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-before");
    let marker = scratch.path().join("child.finished");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[&format!("--marker={}", marker.display())]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &|| Some(2i32)).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    settle_after_skipped_launch(scratch.path());
    assert!(!marker.exists(), "a stopped run launched its child");
}

#[test]
fn streamed_stop_kills_an_owned_tree_that_ignores_it() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-blocked");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let stop = stop_when_armed(&lock, 15);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 15i32 }
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_drain_is_bounded_when_a_descendant_keeps_stdout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let gate = scratch.path().join("main.gate");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--stdout-text=first",
            "--detached-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
            "--hold",
            &format!("--gate={}", gate.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let exit_once_copied = open_once_copied(&sink, b"first", &gate);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &exit_once_copied).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
    assert_eq!(sink.bytes(), b"first");
}

#[test]
fn streamed_stop_with_both_streams_forwarded_kills_the_owned_tree() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-both");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let out = Sink::default();
    let err = Sink::default();
    let spec = streamed_both(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &out,
        &err,
        StreamGroup::Owned,
    );
    let stop = stop_when_armed(&lock, 15);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 15i32 }
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_drain_is_bounded_when_a_descendant_keeps_stderr() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let gate = scratch.path().join("main.gate");
    let out = Sink::default();
    let err = Sink::default();
    let mut spec = streamed_both(
        scratch.path(),
        probe_argv(&[
            "--stderr-text=first",
            "--detached-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
            "--hold",
            &format!("--gate={}", gate.display()),
        ]),
        &out,
        &err,
        StreamGroup::Owned,
    );
    spec.stdout = StreamOutput::Inherit;
    let exit_once_copied = open_once_copied(&err, b"first", &gate);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &exit_once_copied).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
    assert_eq!(err.bytes(), b"first");
    assert_eq!(out.bytes(), Vec::<u8>::new());
}

#[test]
fn streamed_stop_during_drain_cleans_up_the_owned_descendant() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-drain");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let (main_lock, main_marker) = lock_and_marker(scratch.path(), "main");
    let main_gate = scratch.path().join("main.gate");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
            "--hold",
            &format!("--gate={}", main_gate.display()),
            &format!("--alive-lock={}", main_lock.display()),
            &format!("--marker={}", main_marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let budget = CleanupBudget {
        drain: Duration::from_secs(3600),
        ..STREAM_BUDGET
    };
    let stop = stop_once_exited(&lock, &main_gate, &main_lock, &main_marker, 2);
    assert_eq!(
        run_streamed(spec, budget, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_terminal_stop_during_drain_returns_without_waiting() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let (main_lock, main_marker) = lock_and_marker(scratch.path(), "main");
    let main_gate = scratch.path().join("main.gate");
    let gate = scratch.path().join("descendant.gate");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
            &format!("--descendant-gate={}", gate.display()),
            "--hold",
            &format!("--gate={}", main_gate.display()),
            &format!("--alive-lock={}", main_lock.display()),
            &format!("--marker={}", main_marker.display()),
        ]),
        &sink,
        StreamGroup::Terminal,
    );
    let budget = CleanupBudget {
        drain: Duration::from_secs(3600),
        ..STREAM_BUDGET
    };
    let stop = stop_once_exited(&lock, &main_gate, &main_lock, &main_marker, 2);
    let outcome = run_streamed(spec, budget, &stop).expect("stop is an outcome");
    let descendant_running = dx_testing::alive_lock_held(&lock) && !marker.exists();
    fs::write(&gate, b"").expect("open the descendant gate");
    assert_released(&lock);
    assert_eq!(outcome, StreamOutcome::Cancelled { signal: 2i32 });
    assert!(
        descendant_running,
        "the run waited for the descendant holding stdout"
    );
}

#[test]
fn streamed_withdraw_before_launch_never_spawns() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-withdraw-before");
    let marker = scratch.path().join("child.finished");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[&format!("--marker={}", marker.display())]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &|| true).expect("withdraw is an outcome"),
        StreamOutcome::Withdrawn
    );
    settle_after_skipped_launch(scratch.path());
    assert!(!marker.exists(), "a withdrawn run launched its child");
}

#[test]
fn streamed_exit_before_withdraw_reports_the_exit() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&["--exit-code=3"]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &|| false).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(3))
    );
}

#[test]
fn streamed_self_exit_stops_the_rest_of_the_owned_group() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-self-exit-group");
    let (lock, marker) = lock_and_marker(scratch.path(), "leftover");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-quiet",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_self_exit_stops_a_descendant_holding_stdout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-self-exit-stdout");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
}

#[cfg(unix)]
#[test]
fn streamed_self_exit_leaves_a_detached_server_running() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-self-exit-server");
    let lock = scratch.path().join("server.alive");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!(
                "--descendant-gate={}",
                scratch.path().join("descendant.gate").display()
            ),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_still_held(&lock);
    fs::write(scratch.path().join("descendant.gate"), b"").expect("open the descendant gate");
    assert_released(&lock);
}

#[test]
fn streamed_withdraw_terminates_the_owned_tree() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-withdraw");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-hold",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let withdraw = withdraw_when_armed(&lock);
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &withdraw).expect("withdraw is an outcome"),
        StreamOutcome::Withdrawn
    );
    assert_cut_short(&lock, &marker);
}

#[cfg(unix)]
#[test]
fn streamed_withdraw_kills_a_tree_that_ignores_sigterm() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-stream-withdraw-ignored");
    let (lock, marker) = lock_and_marker(scratch.path(), "child");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--ignore-sigterm",
            "--hold",
            &format!("--alive-lock={}", lock.display()),
            &format!("--marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let withdraw = withdraw_when_armed(&lock);
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &withdraw).expect("withdraw is an outcome"),
        StreamOutcome::Withdrawn
    );
    assert_cut_short(&lock, &marker);
}

#[cfg(unix)]
#[test]
fn streamed_stop_during_withdraw_is_a_cancel() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let sink = Sink::default();
    let lock = scratch.path().join("child.alive");
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--ignore-sigterm",
            "--hold",
            &format!("--alive-lock={}", lock.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let consulted = AtomicBool::new(false);
    let withdraw = || {
        let due = lock.exists();
        if due {
            consulted.store(true, Ordering::SeqCst);
        }
        due
    };
    let stop = || consulted.load(Ordering::SeqCst).then_some(2i32);
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &stop, &withdraw).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    assert!(
        consulted.load(Ordering::SeqCst),
        "withdraw was never consulted"
    );
}

#[test]
fn a_stop_seen_after_spawning_cancels_the_run() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&["--hold"]),
        &sink,
        StreamGroup::Owned,
    );
    let calls = AtomicUsize::new(0);
    let stop = || (calls.fetch_add(1, Ordering::SeqCst) > 0).then_some(2i32);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
}
