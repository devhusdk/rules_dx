//! The kcov launcher runs the upstream test through the runfiles manifest.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use std::env;
    use std::path::{self, Path, PathBuf};
    use std::process::Command;

    const UPSTREAM: &str = "_main/pkg/upstream";

    const SELF: &str = "_main";
    const CONSUMER: &str = "rules_dx+";

    struct Launch {
        stderr: String,
        stdout: String,
        success: bool,
    }

    fn absolute(var: &str) -> PathBuf {
        path::absolute(dx_testing::env_file(var)).unwrap_or_else(|error| panic!("{var}: {error}"))
    }

    fn runfiles_bash() -> PathBuf {
        let found = dx_testing::rlocation("bazel_tools/tools/bash/runfiles/runfiles.bash")
            .expect("runfiles.bash is in the runfiles");
        path::absolute(&found).expect("runfiles.bash resolves")
    }

    fn launch(name: &str, key: &str, coverage: Option<&Path>) -> Launch {
        launch_in(name, SELF, key, coverage)
    }

    fn launch_in(name: &str, repo: &str, key: &str, coverage: Option<&Path>) -> Launch {
        let dir = dx_testing::scratch_dir(name);
        let upstream = env::current_exe().expect("the test binary path");
        let manifest = dir.join("MANIFEST");
        let mapping = dir.join("_repo_mapping");
        dx_testing::write_text(
            &mapping,
            &format!(",rules_dx,{repo}\n{repo},rules_dx,{repo}\n"),
        );
        dx_testing::write_text(
            &manifest,
            &format!(
                "_repo_mapping {}\nbazel_tools/tools/bash/runfiles/runfiles.bash {}\n{repo}/tools/coverage/lib/runfile.sh {}\n{UPSTREAM} {}\n",
                mapping.display(),
                runfiles_bash().display(),
                absolute("DX_RUNFILE_LIB").display(),
                upstream.display(),
            ),
        );
        let mut command = Command::new(absolute("DX_KCOV_LAUNCHER"));
        drop(
            command
                .args(["--list"])
                .env("RUNFILES_MANIFEST_FILE", &manifest)
                .env("DX_KCOV_UPSTREAM", key)
                .env_remove("RUNFILES_DIR")
                .env_remove("TEST_SRCDIR")
                .env_remove("RUNFILES_MANIFEST_ONLY")
                .env_remove("COVERAGE_DIR"),
        );
        if let Some(dir_for_coverage) = coverage {
            drop(command.env("COVERAGE_DIR", dir_for_coverage));
        }
        let output = command.output().expect("kcov_launcher runs");
        Launch {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    fn ran_upstream(launch: &Launch) -> bool {
        launch.stdout.contains("runfile_reads_the_manifest_entry")
    }

    #[test]
    fn runfile_reads_the_manifest_entry() {
        let launch = launch("runfile_reads_the_manifest_entry", UPSTREAM, None);
        assert!(
            launch.success && ran_upstream(&launch),
            "the upstream did not run through the manifest entry:\n{}{}",
            launch.stdout,
            launch.stderr
        );
    }

    #[test]
    fn launcher_finds_runfile_sh_in_a_consumer() {
        let launch = launch_in(
            "launcher_finds_runfile_sh_in_a_consumer",
            CONSUMER,
            UPSTREAM,
            None,
        );
        assert!(
            launch.success && ran_upstream(&launch),
            "the launcher did not find runfile.sh under {CONSUMER}:\n{}{}",
            launch.stdout,
            launch.stderr
        );
    }

    #[test]
    fn runfile_does_not_prefix_match() {
        let launch = launch(
            "runfile_does_not_prefix_match",
            &format!("{UPSTREAM}.bak"),
            None,
        );
        assert!(
            !launch.success && !ran_upstream(&launch),
            "prefix match ran the upstream:\n{}",
            launch.stdout
        );
    }

    #[test]
    fn runfile_returns_nothing_for_a_missing_entry() {
        let launch = launch(
            "runfile_returns_nothing_for_a_missing_entry",
            "_main/pkg/missing",
            None,
        );
        assert!(
            !launch.success && !ran_upstream(&launch),
            "missing entry ran the upstream:\n{}",
            launch.stdout
        );
    }

    #[test]
    fn passthrough_returns_under_coverage() {
        let coverage = dx_testing::scratch_dir("passthrough_returns_under_coverage").join("cov");
        let launch = launch(
            "passthrough_returns_under_coverage_run",
            UPSTREAM,
            Some(&coverage),
        );
        assert!(
            !ran_upstream(&launch),
            "passthrough ran with COVERAGE_DIR set:\n{}",
            launch.stdout
        );
    }
}
