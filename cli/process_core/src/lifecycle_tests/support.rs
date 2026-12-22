use crate::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, EnvPolicy, Exit, SpawnSpec,
    StreamGroup, StreamOutput, StreamSpec, StreamStdin,
};
use alloc::fmt;
use alloc::sync::Arc;
use core::cell::Cell;
use core::time::Duration;
use dx_testing::assert_alive_lock_released as assert_released;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub(super) const INTERACTIVE: CleanupBudget = CleanupBudget {
    graceful: Duration::from_millis(100),
    forced: Duration::from_millis(100),
    drain: Duration::from_millis(100),
};

pub(super) const STREAM_BUDGET: CleanupBudget = CleanupBudget {
    graceful: Duration::from_millis(300),
    forced: Duration::from_millis(300),
    drain: Duration::from_millis(400),
};

// Why: a run returns once its drain limit passes, so a test that compares the whole output waits for the end of the pipe instead.
pub(super) fn until_end_of_output() -> CleanupBudget {
    CleanupBudget {
        drain: dx_test_wait::time_left(),
        ..STREAM_BUDGET
    }
}

#[derive(Clone, Default)]
pub(super) struct Sink(Arc<Mutex<Vec<u8>>>);

impl io::Write for Sink {
    fn by_ref(&mut self) -> &mut Self
    where
        Self: Sized,
    {
        self
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_poisoned| io::Error::other("sink lock"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write(buf).map(drop)
    }

    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> io::Result<()> {
        self.write_all(args.to_string().as_bytes())
    }

    fn write_vectored(&mut self, bufs: &[io::IoSlice<'_>]) -> io::Result<usize> {
        let mut written = 0usize;
        for buf in bufs {
            written = written.saturating_add(self.write(buf)?);
        }
        Ok(written)
    }
}

impl Sink {
    pub(super) fn bytes(&self) -> Vec<u8> {
        self.0.lock().expect("sink lock").clone()
    }
}

pub(super) fn probe_argv(flags: &[&str]) -> Vec<OsString> {
    let mut argv = vec![dx_testing::process_probe().into_os_string()];
    argv.extend(flags.iter().map(OsString::from));
    argv
}

pub(super) fn controlled_spec(cwd: &Path, argv: Vec<OsString>, timeout: Duration) -> SpawnSpec {
    SpawnSpec {
        argv,
        cwd: cwd.to_path_buf(),
        env: EnvPolicy::Controlled { vars: Vec::new() },
        capture: CapturePolicy {
            max_bytes: 1024 * 1024,
        },
        timeout,
        descendants: Descendants::Owned,
    }
}

pub(super) fn finished(outcome: ChildOutcome, expectation: &str) -> (Exit, Vec<u8>, Vec<u8>) {
    match outcome {
        ChildOutcome::Finished {
            exit,
            stderr,
            stdout,
        } => (exit, stdout, stderr),
        // LCOV_EXCL_START - reason: failure-only arm or message, never evaluated when the test passes, issue: 8104
        ChildOutcome::TimedOut => panic!("{expectation}, got a timeout"),
        ChildOutcome::OutputTooLarge { limit } => {
            panic!("{expectation}, got output past {limit} bytes")
        } // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    }
}

pub(super) fn ambient_probe_env() -> Vec<(OsString, OsString)> {
    vec![(OsString::from("DX_LIFECYCLE_PROBE"), OsString::from("kept"))]
}

#[track_caller]
pub(super) fn assert_cut_short(lock: &Path, marker: &Path) {
    assert_released(lock);
    assert!(
        !marker.exists(),
        "the probe ran to its end instead of being stopped: {}",
        marker.display()
    );
}

pub(super) fn lock_and_marker(dir: &Path, name: &str) -> (PathBuf, PathBuf) {
    (
        dir.join(format!("{name}.alive")),
        dir.join(format!("{name}.finished")),
    )
}

#[cfg(unix)]
pub(super) fn blocked(dir: &Path) -> String {
    format!(
        "mkfifo \"{0}\" && read -r line < \"{0}\"",
        dir.join("blocked.fifo").display()
    )
}

pub(super) fn streamed(
    cwd: &Path,
    argv: Vec<OsString>,
    sink: &Sink,
    group: StreamGroup,
) -> StreamSpec {
    StreamSpec {
        argv,
        cwd: cwd.to_path_buf(),
        env: EnvPolicy::Inherited { extra: Vec::new() },
        stdin: StreamStdin::Inherit,
        stdout: StreamOutput::Forward(Box::new(sink.clone())),
        stderr: StreamOutput::Inherit,
        group,
        held: Vec::new(),
    }
}

pub(super) fn streamed_both(
    cwd: &Path,
    argv: Vec<OsString>,
    out: &Sink,
    err: &Sink,
    group: StreamGroup,
) -> StreamSpec {
    let mut spec = streamed(cwd, argv, out, group);
    spec.stderr = StreamOutput::Forward(Box::new(err.clone()));
    spec
}

pub(super) fn never() -> Option<i32> {
    None
}

pub(super) fn stop_when_armed(lock: &Path, signal: i32) -> impl Fn() -> Option<i32> {
    let owned_lock = lock.to_path_buf();
    move || owned_lock.exists().then_some(signal)
}

pub(super) fn withdraw_when_armed(lock: &Path) -> impl Fn() -> bool {
    let owned_lock = lock.to_path_buf();
    move || owned_lock.exists()
}

pub(super) fn stop_once_exited(
    armed: &Path,
    gate: &Path,
    lock: &Path,
    marker: &Path,
    signal: i32,
) -> impl Fn() -> Option<i32> {
    let (owned_armed, owned_gate) = (armed.to_path_buf(), gate.to_path_buf());
    let (owned_lock, owned_marker) = (lock.to_path_buf(), marker.to_path_buf());
    let opened = Cell::new(false);
    move || {
        if opened.get() {
            return (owned_marker.exists() && !dx_testing::alive_lock_held(&owned_lock))
                .then_some(signal);
        }
        if owned_armed.exists() {
            fs::write(&owned_gate, b"").expect("open the main gate");
            opened.set(true);
        }
        None
    }
}
