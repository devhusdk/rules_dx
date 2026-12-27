#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::path::{self, Path, PathBuf};
    use std::process::Command;

    const CONSUMER: &str = "rules_dx+";
    const LAUNCHER: &str = "_main/tools/coverage/kcov/kcov_launcher ";
    const SELF: &str = "_main";
    const UPSTREAM: &str = "_main/pkg/upstream";
    const SPACED: &str = "_main/pkg/up stream";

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

    fn external_entries(repo: &str) -> String {
        let tree = ["RUNFILES_DIR", "TEST_SRCDIR"]
            .into_iter()
            .filter_map(env::var_os)
            .map(|dir| Path::new(&dir).join("MANIFEST"));
        let Some(real) = env::var_os("RUNFILES_MANIFEST_FILE")
            .map(PathBuf::from)
            .into_iter()
            .chain(tree)
            .find(|path| path.is_file())
        else {
            return String::new();
        };
        let text = std::fs::read_to_string(&real)
            .unwrap_or_else(|error| panic!("{}: {error}", real.display()));
        text.lines()
            .filter(|line| {
                let key = line.trim_start_matches(' ');
                // Why: on Windows the launcher finds its own script through the manifest.
                key.starts_with(LAUNCHER)
                    || [
                        "_repo_mapping",
                        "bazel_tools/",
                        "_main/",
                        &format!("{repo}/"),
                    ]
                    .iter()
                    .all(|own| !key.starts_with(own))
            })
            .flat_map(|line| [line, "\n"])
            .collect()
    }

    fn launch(name: &str, key: &str, coverage: Option<&Path>) -> Launch {
        launch_in(name, SELF, key, coverage)
    }

    fn launch_in(name: &str, repo: &str, key: &str, coverage: Option<&Path>) -> Launch {
        let scratch = dx_test_scratch::tempdir(name);
        let dir = scratch.path();
        let upstream = env::current_exe().expect("the test binary path");
        let manifest = dir.join("MANIFEST");
        let mapping = dir.join("_repo_mapping");
        dx_testing::write(
            &mapping,
            format!(",rules_dx,{repo}\n{repo},rules_dx,{repo}\n"),
        );
        dx_testing::write(
            &manifest,
            format!(
                "_repo_mapping {}\nbazel_tools/tools/bash/runfiles/runfiles.bash {}\n{repo}/tools/coverage/lib/runfile.sh {}\n{UPSTREAM} {}\n {} {}\n{}",
                manifest_value(&mapping),
                manifest_value(&runfiles_bash()),
                manifest_value(&absolute("DX_RUNFILE_LIB")),
                manifest_value(&upstream),
                escaped(SPACED),
                escaped(&manifest_value(&upstream)),
                external_entries(repo),
            ),
        );
        let mut command = Command::new(absolute("DX_KCOV_LAUNCHER"));
        let configured = command
            .args(["--list"])
            .env("RUNFILES_MANIFEST_FILE", &manifest)
            .env("DX_KCOV_UPSTREAM", key)
            .env_remove("RUNFILES_DIR")
            .env_remove("TEST_SRCDIR")
            .env_remove("RUNFILES_MANIFEST_ONLY")
            .env_remove("COVERAGE_DIR");
        let with_coverage = match coverage {
            Some(coverage_dir) => configured.env("COVERAGE_DIR", coverage_dir),
            None => configured,
        };
        let output = with_coverage.run_output().expect("kcov_launcher runs");
        Launch {
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            success: output.status.success(),
        }
    }

    fn manifest_value(path: &Path) -> String {
        // Why: Bazel writes manifest values with forward slashes on Windows, and runfiles.bash finds runfiles.sh next to its own path by the last '/'.
        path.display().to_string().replace('\\', "/")
    }

    fn escaped(text: &str) -> String {
        text.replace('\\', "\\b").replace(' ', "\\s")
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
    fn runfile_unescapes_a_spaced_manifest_entry() {
        let launch = launch("runfile_unescapes_a_spaced_manifest_entry", SPACED, None);
        assert!(
            launch.success && ran_upstream(&launch),
            "the upstream did not run through the escaped manifest entry:\n{}{}",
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
        let scratch = dx_test_scratch::tempdir("dx-runfile-coverage-");
        let coverage = scratch.path().join("cov");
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
