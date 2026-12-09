use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Cli.
#[derive(Debug)]
pub struct Cli {
    cwd: Option<PathBuf>,
    name: &'static str,
    prefix: &'static str,
}

impl Cli {
    /// Assert fails.
    #[track_caller]
    #[inline]
    pub fn assert_fails(&self, args: &[&str], code: i32, reason: &str) {
        let run = self.run(args, None);
        assert_eq!(run.status.code(), Some(code));
        assert_eq!(stderr(&run), format!("{}: {reason}\n", self.name));
    }

    #[track_caller]
    #[expect(
        clippy::expect_used,
        reason = "test helper: a failed setup fails the test"
    )]
    /// Assert malformed files.
    #[inline]
    pub fn assert_malformed_files(&self, cases: &[(&str, &str)]) {
        for (var, reason) in cases {
            let file = crate::env_file(var);
            let path = file.to_str().expect("utf-8 path");
            let run = self.run(&["--file", path, "list"], None);
            assert_eq!(run.status.code(), Some(3i32), "{var}");
            assert_eq!(stderr(&run), format!("{}: {reason}\n", self.name), "{var}");
        }
    }

    /// Assert usage exits 2.
    #[track_caller]
    #[inline]
    pub fn assert_usage_exits_2(&self, args: &[&str]) {
        let run = self.run(args, None);
        assert_eq!(run.status.code(), Some(2i32));
        assert!(stderr(&run).starts_with("usage:"));
    }

    /// Command.
    #[must_use]
    #[inline]
    pub fn command(&self, bin: &Path, args: &[&str], working_dir: Option<&Path>) -> Command {
        let mut command = Command::new(bin);
        let _unused1 = command.args(args);
        if let Some(cwd) = &self.cwd {
            let _unused2 = command.current_dir(cwd);
        }
        let _unused3 = command.env_remove("BUILD_WORKING_DIRECTORY");
        let _unused4 = command.env_remove(format!("{}_FILE", self.prefix));
        if let Some(dir) = working_dir {
            let _unused5 = command.env("BUILD_WORKING_DIRECTORY", dir);
        }
        command
    }

    /// In dir.
    #[must_use]
    #[inline]
    pub fn in_dir(mut self, dir: &Path) -> Self {
        self.cwd = Some(dir.to_path_buf());
        self
    }

    /// New.
    #[must_use]
    #[inline]
    pub const fn new(name: &'static str, prefix: &'static str) -> Self {
        Self {
            cwd: None,
            name,
            prefix,
        }
    }

    /// Run.
    #[must_use]
    #[inline]
    pub fn run(&self, args: &[&str], working_dir: Option<&Path>) -> Output {
        let bin = crate::env_file(&format!("{}_BIN", self.prefix));
        self.run_bin(&bin, args, working_dir)
    }

    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "test helper: a failed spawn fails the test"
    )]
    /// Run beside.
    #[track_caller]
    #[inline]
    pub fn run_beside(&self, json_var: &str, args: &[&str]) -> Output {
        let json = crate::env_file(json_var);
        let dir = json.parent().expect("parent").to_path_buf();
        self.run(args, Some(&dir))
    }

    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "test helper: a failed spawn fails the test"
    )]
    /// Run bin.
    #[inline]
    pub fn run_bin(&self, bin: &Path, args: &[&str], working_dir: Option<&Path>) -> Output {
        self.command(bin, args, working_dir)
            .output()
            .expect("fixture cli runs")
    }
}

/// Stderr.
#[must_use]
#[inline]
pub fn stderr(run: &Output) -> String {
    text(&run.stderr)
}

/// Stdout.
#[must_use]
#[inline]
pub fn stdout(run: &Output) -> String {
    text(&run.stdout)
}

/// Text.
#[must_use]
#[inline]
pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}
