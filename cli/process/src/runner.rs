#[cfg(test)]
#[path = "runner_tests.rs"]
pub(crate) mod runner_tests;
use alloc::sync::Arc;
use core::cell::Cell;
use core::fmt;
use core::marker::PhantomData;
use core::time::Duration;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal as _, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::lifecycle::{
    self, CleanupBudget, EnvPolicy, StreamGroup, StreamOutcome, StreamOutput, StreamSpec,
    StreamStdin,
};
use crate::{ChildStatus, Runner, state_loss, stderr_tail};
use dx_process_core::bazel_prints;

const STREAM_CLEANUP: CleanupBudget = CleanupBudget::new(
    Duration::from_secs(5),
    Duration::from_secs(2),
    Duration::from_secs(10),
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InheritStdout {
    Always,
    AppOnly,
    Never,
}

type Stop = (fn(i32), i32);

static LOW_DISK_WARNED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static STOPS_HELD: Cell<usize> = const { Cell::new(0) };
    static HELD_STOP: Cell<Option<Stop>> = const { Cell::new(None) };
}

#[derive(Debug)]
#[must_use]
pub struct StopHold(PhantomData<*const ()>);

impl StopHold {
    #[inline]
    pub fn start() -> Self {
        STOPS_HELD.set(STOPS_HELD.get().saturating_add(1));
        Self(PhantomData)
    }
}

impl Drop for StopHold {
    #[inline]
    fn drop(&mut self) {
        let held = STOPS_HELD.get().saturating_sub(1);
        STOPS_HELD.set(held);
        if held == 0
            && let Some((on_stop, signal)) = HELD_STOP.take()
        {
            on_stop(signal);
        }
    }
}

#[derive(Clone, Default)]
struct Held(Arc<Mutex<Vec<u8>>>);

impl Held {
    fn take(&self) -> Vec<u8> {
        core::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Write for Held {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BinaryLauncher {
    cleanup: CleanupBudget,
    inherit_stdout: InheritStdout,
    on_stop: fn(i32),
    stop: fn() -> Option<i32>,
}

impl BinaryLauncher {
    fn child_status(&self, outcome: StreamOutcome) -> Option<ChildStatus> {
        if let StreamOutcome::Exited(exit) = outcome {
            Some(exit.into())
        } else if let StreamOutcome::Cancelled { signal } = outcome {
            self.stopped_by(signal);
            Some(ChildStatus::signalled(None))
        } else {
            None
        }
    }
    #[inline]
    pub fn new(inherit_stdout: InheritStdout, on_stop: fn(i32)) -> Self {
        Self {
            cleanup: STREAM_CLEANUP,
            inherit_stdout,
            on_stop,
            stop: crate::interrupted,
        }
    }

    fn stopped_by(&self, signal: i32) {
        if STOPS_HELD.get() > 0 {
            HELD_STOP.set(Some((self.on_stop, signal)));
        } else {
            (self.on_stop)(signal);
        }
    }

    fn builds_inherit_stdout(&self) -> bool {
        self.inherit_stdout == InheritStdout::Always
    }

    fn spawn_streamed(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        clear_env: bool,
    ) -> io::Result<ChildStatus> {
        let spec = stream_spec(
            argv,
            cwd,
            env,
            clear_env,
            self.builds_inherit_stdout(),
            Vec::new(),
            true,
        );
        Ok(self
            .stream(spec)?
            .unwrap_or_else(|| ChildStatus::signalled(None)))
    }

    fn run_with_stdout_into(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        stdout: Box<dyn Write + Send>,
    ) -> io::Result<ChildStatus> {
        let mut spec = stream_spec(argv, cwd, env, false, false, Vec::new(), true);
        spec.stdout = StreamOutput::Forward(stdout);
        Ok(self
            .stream(spec)?
            .unwrap_or_else(|| ChildStatus::signalled(None)))
    }

    fn run_held(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        shown: &mut dyn Write,
    ) -> io::Result<ChildStatus> {
        let stdout = Held::default();
        let messages = Held::default();
        let (kept, stderr) =
            bazel_prints::print_filtered(argv.to_vec(), Box::new(messages.clone()));
        let mut spec = stream_spec(&kept, cwd, env, false, false, Vec::new(), true);
        spec.stdout = StreamOutput::Forward(Box::new(stdout.clone()));
        spec.stderr = StreamOutput::Forward(stderr);
        let status = self
            .stream(spec)?
            .unwrap_or_else(|| ChildStatus::signalled(None));
        if status.code == Some(0i32) {
            bazel_prints::write_print_warnings(&messages.take(), shown)?;
        } else {
            shown.write_all(&stdout.take())?;
            shown.write_all(&messages.take())?;
        }
        Ok(status)
    }

    #[inline]
    pub fn stream(&self, spec: StreamSpec) -> io::Result<Option<ChildStatus>> {
        let outcome = watched(spec, |spec| {
            lifecycle::run_streamed(spec, self.cleanup, &self.stop)
        })?;
        Ok(self.child_status(outcome))
    }

    fn stream_until(&self, spec: StreamSpec, poll: &dyn Fn() -> bool) -> io::Result<StreamOutcome> {
        watched(spec, |spec| {
            lifecycle::run_streamed_until(spec, self.cleanup, &self.stop, poll)
        })
    }
}

impl Runner for BinaryLauncher {
    #[inline]
    fn claim_low_disk_warning(&self) -> bool {
        !LOW_DISK_WARNED.swap(true, Ordering::Relaxed)
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        crate::disk_space(path).map(|space| space.free)
    }

    #[inline]
    fn pinned_tool(&self, var: &str) -> crate::PinnedVar {
        crate::pinned_env(var)
    }

    #[inline]
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.spawn_streamed(argv, cwd, env, false)
    }

    #[inline]
    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&File],
    ) -> io::Result<Option<ChildStatus>> {
        let clones = held
            .iter()
            .map(|file| file.try_clone())
            .collect::<io::Result<Vec<File>>>()?;
        let mut spec = stream_spec(
            argv,
            cwd,
            env,
            false,
            self.inherit_stdout != InheritStdout::Never,
            clones,
            false,
        );
        let Some(poll) = withdraw else {
            return self.stream(spec);
        };
        spec.stdin = StreamStdin::Null;
        spec.group = StreamGroup::Owned;
        let outcome = self.stream_until(spec, poll)?;
        Ok(self.child_status(outcome))
    }
    #[inline]
    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.spawn_streamed(argv, cwd, env, true)
    }

    #[inline]
    fn run_quietly(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        if io::stderr().is_terminal() {
            self.run(argv, cwd, env)
        } else {
            self.run_held(argv, cwd, env, &mut stderr_tail::Tee)
        }
    }

    #[inline]
    fn run_without_stdout(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.run_with_stdout_into(argv, cwd, env, Box::new(io::sink()))
    }

    #[inline]
    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        let spec = stream_spec(
            argv,
            cwd,
            env,
            false,
            self.builds_inherit_stdout(),
            Vec::new(),
            true,
        );
        let outcome = self.stream_until(spec, &|| {
            watch();
            false
        })?;
        watch();
        Ok(self
            .child_status(outcome)
            .unwrap_or_else(|| ChildStatus::signalled(None)))
    }

    #[inline]
    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        let mut spec = stream_spec(
            argv,
            cwd,
            env,
            false,
            self.builds_inherit_stdout(),
            Vec::new(),
            true,
        );
        spec.stdin = StreamStdin::Null;
        spec.group = StreamGroup::Owned;
        let outcome = self.stream_until(spec, withdraw)?;
        Ok(self.child_status(outcome))
    }

    #[inline]
    fn tool_version(&self, path: &Path) -> Option<String> {
        let version = crate::version_line(path, &self.stop);
        if version.is_none()
            && let Some(signal) = (self.stop)()
        {
            self.stopped_by(signal);
        }
        version
    }
}

pub struct Holding<'runner> {
    held: Vec<&'runner File>,
    inner: &'runner dyn Runner,
}

impl fmt::Debug for Holding<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Holding")
            .field("held", &self.held)
            .finish_non_exhaustive()
    }
}

impl<'runner> Holding<'runner> {
    #[inline]
    pub fn new(inner: &'runner dyn Runner, held: Vec<&'runner File>) -> Self {
        Self { held, inner }
    }
}

impl Runner for Holding<'_> {
    #[inline]
    fn claim_low_disk_warning(&self) -> bool {
        self.inner.claim_low_disk_warning()
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    #[inline]
    fn pinned_tool(&self, var: &str) -> crate::PinnedVar {
        self.inner.pinned_tool(var)
    }
    #[inline]
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.inner.run(argv, cwd, env)
    }

    #[inline]
    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&File],
    ) -> io::Result<Option<ChildStatus>> {
        let all: Vec<&File> = self
            .held
            .iter()
            .copied()
            .chain(held.iter().copied())
            .collect();
        self.inner.run_app(argv, cwd, env, withdraw, &all)
    }

    #[inline]
    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.inner.run_hermetic(argv, cwd, env)
    }

    #[inline]
    fn run_quietly(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.inner.run_quietly(argv, cwd, env)
    }

    #[inline]
    fn run_without_stdout(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.inner.run_without_stdout(argv, cwd, env)
    }

    #[inline]
    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        self.inner.run_watched(argv, cwd, env, watch)
    }

    #[inline]
    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        self.inner.run_withdrawable(argv, cwd, env, withdraw)
    }

    #[inline]
    fn tool_version(&self, path: &Path) -> Option<String> {
        self.inner.tool_version(path)
    }

    #[inline]
    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

fn watched<T>(
    mut spec: StreamSpec,
    run: impl FnOnce(StreamSpec) -> io::Result<T>,
) -> io::Result<T> {
    let watch = dx_process_core::state_loss::watch(&mut spec);
    let argv = watch.is_some().then(|| spec.argv.clone());
    let result = run(spec);
    let evidence = argv.as_deref().and_then(state_loss::bep_evidence);
    if let Some(watch) = watch {
        let reported = evidence
            .as_ref()
            .map(state_loss::reported)
            .unwrap_or_default();
        watch.finish(reported, state_loss::bep_stderr);
        stderr_tail::record_evidence(evidence);
    }
    result
}

fn stream_spec(
    argv: &[String],
    cwd: &Path,
    env: &[(&str, &str)],
    clear_env: bool,
    inherit_stdout: bool,
    held: Vec<File>,
    capture: bool,
) -> StreamSpec {
    let vars = env
        .iter()
        .map(|pair| ((*pair.0).into(), (*pair.1).into()))
        .collect();
    let ui = if capture {
        stderr_tail::keep_terminal_ui(argv)
    } else {
        argv.to_vec()
    };
    let (kept, stderr) = bazel_stderr(ui, cwd, capture);
    let mut spec = StreamSpec::new(
        kept.iter().map(Into::into).collect(),
        cwd.to_path_buf(),
        if clear_env {
            EnvPolicy::Controlled { vars }
        } else {
            EnvPolicy::Inherited { extra: vars }
        },
        lifecycle::stream_group(),
    );
    spec.stdout = if inherit_stdout {
        StreamOutput::Inherit
    } else if matches!(stderr, StreamOutput::Forward(_)) {
        StreamOutput::Forward(Box::new(stderr_tail::Tee))
    } else {
        StreamOutput::Forward(Box::new(io::stderr()))
    };
    spec.stderr = stderr;
    spec.held = held;
    spec
}

fn bazel_stderr(argv: Vec<String>, cwd: &Path, capture: bool) -> (Vec<String>, StreamOutput) {
    let Some(program) = argv.first().map(AsRef::as_ref) else {
        return (argv, StreamOutput::Inherit);
    };
    if stderr_tail::wanted(program) {
        stderr_tail::start(cwd);
    }
    if !capture {
        return (argv, StreamOutput::Inherit);
    }
    if !stderr_tail::copy_wanted(program) {
        return (bazel_prints::unfiltered(argv), StreamOutput::Inherit);
    }
    let (kept, stderr) = bazel_prints::print_filtered(argv, Box::new(stderr_tail::Tee));
    (kept, StreamOutput::Forward(stderr))
}
