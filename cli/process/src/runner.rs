#[cfg(test)]
#[path = "runner_tests.rs"]
mod runner_tests;
use core::fmt;
use core::time::Duration;
use std::fs::File;
use std::io;
use std::path::Path;

use crate::lifecycle::{
    self, CleanupBudget, EnvPolicy, StreamGroup, StreamOutcome, StreamOutput, StreamSpec,
    StreamStdin,
};
use crate::{ChildStatus, Runner, stderr_tail};
use core::convert::AsRef;

const STREAM_CLEANUP: CleanupBudget = CleanupBudget {
    graceful: Duration::from_secs(10),
    forced: Duration::from_secs(2),
    drain: Duration::from_secs(5),
};

/// Binary runner.
#[derive(Clone, Copy, Debug)]
pub struct BinaryLauncher {
    inherit_stdout: bool,
    on_stop: fn(i32),
    stop: fn() -> Option<i32>,
}

impl BinaryLauncher {
    fn child_status(&self, outcome: StreamOutcome) -> Option<ChildStatus> {
        match outcome {
            StreamOutcome::Exited(exit) => Some(exit.into()),
            StreamOutcome::Cancelled { signal } => {
                (self.on_stop)(signal);
                Some(ChildStatus::signalled(None))
            }
            StreamOutcome::Withdrawn => None,
        }
    }
    /// New.
    #[inline]
    pub fn new(inherit_stdout: bool, on_stop: fn(i32)) -> Self {
        Self {
            inherit_stdout,
            on_stop,
            stop: crate::interrupted,
        }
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
            self.inherit_stdout,
            Vec::new(),
            true,
        );
        Ok(self
            .stream(spec)?
            .unwrap_or_else(|| ChildStatus::signalled(None)))
    }

    /// Stream.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn stream(&self, spec: StreamSpec) -> io::Result<Option<ChildStatus>> {
        let outcome = lifecycle::run_streamed(spec, STREAM_CLEANUP, &self.stop)?;
        Ok(self.child_status(outcome))
    }
}

impl Runner for BinaryLauncher {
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
        let mut spec = stream_spec(argv, cwd, env, false, self.inherit_stdout, clones, false);
        let Some(poll) = withdraw else {
            return self.stream(spec);
        };
        spec.stdin = StreamStdin::Null;
        spec.group = StreamGroup::Owned;
        let outcome = lifecycle::run_streamed_until(spec, STREAM_CLEANUP, &self.stop, poll)?;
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
    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        let spec = stream_spec(argv, cwd, env, false, self.inherit_stdout, Vec::new(), true);
        let outcome = lifecycle::run_streamed_until(spec, STREAM_CLEANUP, &self.stop, &|| {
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
        let mut spec = stream_spec(argv, cwd, env, false, self.inherit_stdout, Vec::new(), true);
        spec.stdin = StreamStdin::Null;
        spec.group = StreamGroup::Owned;
        let outcome = lifecycle::run_streamed_until(spec, STREAM_CLEANUP, &self.stop, withdraw)?;
        Ok(self.child_status(outcome))
    }

    #[inline]
    fn tool_version(&self, path: &Path) -> Option<String> {
        let version = crate::version_line(path, &self.stop);
        if version.is_none()
            && let Some(signal) = (self.stop)()
        {
            (self.on_stop)(signal);
        }
        version
    }
}

/// Holding.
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
    /// New.
    #[inline]
    pub fn new(inner: &'runner dyn Runner, held: Vec<&'runner File>) -> Self {
        Self { held, inner }
    }
}

impl Runner for Holding<'_> {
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
    let kept = if capture {
        stderr_tail::keep_terminal_ui(argv)
    } else {
        argv.to_vec()
    };
    StreamSpec {
        argv: kept.iter().map(Into::into).collect(),
        cwd: cwd.to_path_buf(),
        env: if clear_env {
            EnvPolicy::Controlled { vars }
        } else {
            EnvPolicy::Inherited { extra: vars }
        },
        stdin: StreamStdin::Inherit,
        stdout: if inherit_stdout {
            StreamOutput::Inherit
        } else {
            StreamOutput::Forward(Box::new(io::stderr()))
        },
        stderr: bazel_stderr(&kept, capture),
        group: lifecycle::stream_group(),
        held,
    }
}

fn bazel_stderr(argv: &[String], capture: bool) -> StreamOutput {
    let Some(program) = argv.first().map(AsRef::as_ref) else {
        return StreamOutput::Inherit;
    };
    if stderr_tail::wanted(program) {
        stderr_tail::clear();
    }
    if capture && stderr_tail::copy_wanted(program) {
        StreamOutput::Forward(Box::new(stderr_tail::Tee))
    } else {
        StreamOutput::Inherit
    }
}
