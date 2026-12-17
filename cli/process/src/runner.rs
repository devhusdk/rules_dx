#[cfg(test)]
#[path = "runner_tests.rs"]
mod runner_tests;
use core::cell::RefCell;
use core::fmt;
use core::time::Duration;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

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

#[derive(Clone, Copy, Debug)]
pub struct BinaryLauncher {
    cleanup: CleanupBudget,
    inherit_stdout: bool,
    on_stop: fn(i32),
    stop: fn() -> Option<i32>,
}

impl BinaryLauncher {
    fn child_status(&self, outcome: StreamOutcome) -> Option<ChildStatus> {
        if let StreamOutcome::Exited(exit) = outcome {
            Some(exit.into())
        } else if let StreamOutcome::Cancelled { signal } = outcome {
            (self.on_stop)(signal);
            Some(ChildStatus::signalled(None))
        } else {
            None
        }
    }
    #[inline]
    pub fn new(inherit_stdout: bool, on_stop: fn(i32)) -> Self {
        Self {
            cleanup: STREAM_CLEANUP,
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
    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        let spec = stream_spec(argv, cwd, env, false, self.inherit_stdout, Vec::new(), true);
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
        let mut spec = stream_spec(argv, cwd, env, false, self.inherit_stdout, Vec::new(), true);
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
            (self.on_stop)(signal);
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

type ModRun = (Vec<String>, PathBuf, Vec<(String, String)>, ChildStatus);

pub struct ModOnce<'runner> {
    inner: &'runner dyn Runner,
    ran: RefCell<Vec<ModRun>>,
}

impl fmt::Debug for ModOnce<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModOnce").finish_non_exhaustive()
    }
}

impl<'runner> ModOnce<'runner> {
    #[inline]
    pub fn new(inner: &'runner dyn Runner) -> Self {
        Self {
            inner,
            ran: RefCell::new(Vec::new()),
        }
    }
}

fn is_mod(argv: &[String]) -> bool {
    argv.iter()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .is_some_and(|verb| verb == "mod")
}

impl Runner for ModOnce<'_> {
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
        if !is_mod(argv) {
            return self.inner.run(argv, cwd, env);
        }
        let vars: Vec<(String, String)> = env
            .iter()
            .map(|pair| (pair.0.to_owned(), pair.1.to_owned()))
            .collect();
        let earlier = self
            .ran
            .borrow()
            .iter()
            .find(|run| run.0 == argv && run.1 == cwd && run.2 == vars)
            .map(|run| run.3);
        if let Some(status) = earlier {
            return Ok(status);
        }
        let status = self.inner.run(argv, cwd, env)?;
        self.ran
            .borrow_mut()
            .push((argv.to_vec(), cwd.to_path_buf(), vars, status));
        Ok(status)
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
        self.inner.run_app(argv, cwd, env, withdraw, held)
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

fn watched<T>(
    mut spec: StreamSpec,
    run: impl FnOnce(StreamSpec) -> io::Result<T>,
) -> io::Result<T> {
    let watch = dx_process_core::state_loss::watch(&mut spec);
    let result = run(spec);
    if let Some(watch) = watch {
        watch.finish(state_loss::bep_stderr);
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
    let (kept, stderr) = bazel_stderr(ui, capture);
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
    } else {
        StreamOutput::Forward(Box::new(io::stderr()))
    };
    spec.stderr = stderr;
    spec.held = held;
    spec
}

fn bazel_stderr(argv: Vec<String>, capture: bool) -> (Vec<String>, StreamOutput) {
    let Some(program) = argv.first().map(AsRef::as_ref) else {
        return (argv, StreamOutput::Inherit);
    };
    if stderr_tail::wanted(program) {
        stderr_tail::clear();
    }
    if !(capture && stderr_tail::copy_wanted(program)) {
        return (argv, StreamOutput::Inherit);
    }
    let (kept, stderr) = bazel_prints::print_filtered(argv, Box::new(stderr_tail::Tee));
    (kept, StreamOutput::Forward(stderr))
}
