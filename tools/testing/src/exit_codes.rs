use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[must_use]
pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[must_use]
pub fn stdout(run: &Output) -> String {
    text(&run.stdout)
}

#[must_use]
pub fn stderr(run: &Output) -> String {
    text(&run.stderr)
}

/// A fixture CLI driven through `{PREFIX}_BIN` and `{PREFIX}_FILE`, whose
/// errors read `{name}: {reason}` on stderr.
pub struct Cli {
    name: &'static str,
    prefix: &'static str,
    cwd: Option<PathBuf>,
}

impl Cli {
    #[must_use]
    pub fn new(name: &'static str, prefix: &'static str) -> Self {
        Self {
            name,
            prefix,
            cwd: None,
        }
    }

    #[must_use]
    pub fn in_dir(mut self, dir: &Path) -> Self {
        self.cwd = Some(dir.to_path_buf());
        self
    }

    #[must_use]
    pub fn command(&self, bin: &Path, args: &[&str], working_dir: Option<&Path>) -> Command {
        let mut command = Command::new(bin);
        command.args(args);
        if let Some(cwd) = &self.cwd {
            command.current_dir(cwd);
        }
        command.env_remove("BUILD_WORKING_DIRECTORY");
        command.env_remove(format!("{}_FILE", self.prefix));
        if let Some(dir) = working_dir {
            command.env("BUILD_WORKING_DIRECTORY", dir);
        }
        command
    }

    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "test helper: a failed spawn fails the test"
    )]
    pub fn run_bin(&self, bin: &Path, args: &[&str], working_dir: Option<&Path>) -> Output {
        self.command(bin, args, working_dir)
            .output()
            .expect("fixture cli runs")
    }

    #[must_use]
    pub fn run(&self, args: &[&str], working_dir: Option<&Path>) -> Output {
        let bin = crate::env_file(&format!("{}_BIN", self.prefix));
        self.run_bin(&bin, args, working_dir)
    }

    #[track_caller]
    pub fn assert_fails(&self, args: &[&str], code: i32, reason: &str) {
        let run = self.run(args, None);
        assert_eq!(run.status.code(), Some(code));
        assert_eq!(stderr(&run), format!("{}: {reason}\n", self.name));
    }

    #[track_caller]
    pub fn assert_usage_exits_2(&self, args: &[&str]) {
        let run = self.run(args, None);
        assert_eq!(run.status.code(), Some(2));
        assert!(stderr(&run).starts_with("usage:"));
    }

    /// Each `(env var, reason)` names a malformed file the CLI must reject with exit 3.
    #[track_caller]
    #[expect(
        clippy::expect_used,
        reason = "test helper: a failed setup fails the test"
    )]
    pub fn assert_malformed_files(&self, cases: &[(&str, &str)]) {
        for (var, reason) in cases {
            let file = crate::env_file(var);
            let path = file.to_str().expect("utf-8 path");
            let run = self.run(&["--file", path, "list"], None);
            assert_eq!(run.status.code(), Some(3), "{var}");
            assert_eq!(stderr(&run), format!("{}: {reason}\n", self.name), "{var}");
        }
    }

    /// Runs `args` with the directory of `{json_var}` as the invoking directory.
    #[must_use]
    #[track_caller]
    #[expect(
        clippy::expect_used,
        reason = "test helper: a failed setup fails the test"
    )]
    pub fn run_beside(&self, json_var: &str, args: &[&str]) -> Output {
        let json = crate::env_file(json_var);
        let dir = json.parent().expect("parent").to_path_buf();
        self.run(args, Some(&dir))
    }
}
