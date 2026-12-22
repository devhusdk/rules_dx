use core::cell::Cell;
use dx_error::EXIT_INFRA;
use dx_process::ChildStatus;
use dx_process::PinnedVar;
use dx_process::Runner;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::Path;

pub(super) struct ChildExits<'runner> {
    infra_code: Cell<bool>,
    inner: &'runner dyn Runner,
}

impl<'runner> ChildExits<'runner> {
    pub(super) const fn new(inner: &'runner dyn Runner) -> Self {
        Self {
            infra_code: Cell::new(false),
            inner,
        }
    }

    fn note(&self, status: ChildStatus) -> ChildStatus {
        if status.code == Some(EXIT_INFRA) {
            self.infra_code.set(true);
        }
        status
    }

    // Why: `3` from Bazel means failed tests, and from `dx run` it is the program's own code.
    pub(super) const fn returned_infra_code(&self) -> bool {
        self.infra_code.get()
    }
}

impl Runner for ChildExits<'_> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.inner
            .run(argv, cwd, env)
            .map(|status| self.note(status))
    }

    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&File],
    ) -> io::Result<Option<ChildStatus>> {
        let status = self.inner.run_app(argv, cwd, env, withdraw, held)?;
        Ok(status.map(|exited| self.note(exited)))
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.inner
            .run_hermetic(argv, cwd, env)
            .map(|status| self.note(status))
    }

    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        self.inner
            .run_watched(argv, cwd, env, watch)
            .map(|status| self.note(status))
    }

    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        let status = self.inner.run_withdrawable(argv, cwd, env, withdraw)?;
        Ok(status.map(|exited| self.note(exited)))
    }

    fn tool_version(&self, path: &Path) -> Option<String> {
        self.inner.tool_version(path)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}
