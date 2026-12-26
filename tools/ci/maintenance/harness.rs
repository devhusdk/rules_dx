use dx_test_scratch::TempDir;
use dx_testing::CommandExt as _;
use std::path::Path;
use std::process::{Command, Output};

const RECORD: &str = "for word in \"${0##*/}\" \"$@\"; do printf '%s ' \"$word\"; done >> \"$DX_CALLS\"\necho >> \"$DX_CALLS\"\n";

pub(crate) struct Harness {
    scratch: TempDir,
}

impl Harness {
    pub(crate) fn new(name: &str, gh: &str) -> Self {
        let harness = Self {
            scratch: dx_test_scratch::tempdir(name),
        };
        dx_testing::shell_script(
            &harness.work().join("bin/gh"),
            &format!("{RECORD}case \"$*\" in\n{gh}\nesac\n"),
        );
        harness
    }

    pub(crate) fn copy(&self, name: &str) -> Self {
        let scratch = dx_test_scratch::tempdir(name);
        dx_testing::copy_tree(self.work(), scratch.path());
        Self { scratch }
    }

    pub(crate) fn work(&self) -> &Path {
        self.scratch.path()
    }

    pub(crate) fn output(&self, script: &str, env: &[(&str, &str)]) -> Output {
        self.output_in(self.work(), script, env)
    }

    pub(crate) fn output_in(&self, dir: &Path, script: &str, env: &[(&str, &str)]) -> Output {
        Command::new("bash")
            .arg(dx_testing::env_file(script))
            .current_dir(dir)
            .env_clear()
            .env(
                "PATH",
                dx_test_git::path_with_git([self.work().join("bin")]),
            )
            .env("DX_CALLS", self.work().join("calls"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GH_REPO", "owner/repo")
            .env("GITHUB_STEP_SUMMARY", self.work().join("summary"))
            .env("RUNNER_TEMP", self.work())
            .envs(env.iter().copied())
            .run_output()
            .unwrap_or_else(|error| panic!("run {script}: {error}"))
    }

    pub(crate) fn run(&self, script: &str, env: &[(&str, &str)]) -> String {
        let done = self.output(script, env);
        dx_testing::assert_success(&done);
        dx_testing::exit_codes::stdout(&done)
    }

    pub(crate) fn calls(&self, wanted: &[&str]) -> Vec<String> {
        dx_testing::read(&self.work().join("calls"))
            .lines()
            .map(str::trim_end)
            .filter(|call| wanted.iter().any(|start| call.starts_with(start)))
            .map(str::to_owned)
            .collect()
    }
}
