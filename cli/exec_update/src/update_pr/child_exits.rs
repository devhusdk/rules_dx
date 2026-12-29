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
    app_infra_code: Cell<bool>,
    inner: &'runner dyn Runner,
}

impl<'runner> ChildExits<'runner> {
    pub(super) const fn new(inner: &'runner dyn Runner) -> Self {
        Self {
            app_infra_code: Cell::new(false),
            inner,
        }
    }

    // Why: `dx run` passes on the program's own code, which can be the infrastructure code too.
    pub(super) const fn program_returned_infra_code(&self) -> bool {
        self.app_infra_code.get()
    }
}

impl Runner for ChildExits<'_> {
    fn claim_low_disk_warning(&self) -> bool {
        self.inner.claim_low_disk_warning()
    }

    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.inner.run(argv, cwd, env)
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
        if status.is_some_and(|exited| exited.code == Some(EXIT_INFRA)) {
            self.app_infra_code.set(true);
        }
        Ok(status)
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.inner.run_hermetic(argv, cwd, env)
    }

    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        self.inner.run_watched(argv, cwd, env, watch)
    }

    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        self.inner.run_withdrawable(argv, cwd, env, withdraw)
    }

    fn tool_version(&self, path: &Path) -> Option<String> {
        self.inner.tool_version(path)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}
