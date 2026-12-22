#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::CommandExt as _;
    use std::process::Command;

    fn run(script: &str, work: &TempDir) -> String {
        let done = Command::new("bash")
            .arg(dx_testing::env_file(script))
            .current_dir(work.path())
            .env("GITHUB_BASE_REF", "main")
            .env("PATH", dx_test_git::path_with_git([]))
            .env("RUNNER_TEMP", work.path().join("temp"))
            .run_output()
            .unwrap_or_else(|error| panic!("run {script}: {error}"));
        dx_testing::assert_success(&done);
        dx_testing::exit_codes::stdout(&done)
    }

    #[test]
    fn origin_head_names_the_first_parent_of_the_merge() {
        let work = dx_test_scratch::tempdir("pin-base");
        let git = |args: &[&str]| dx_test_git::git_ok(work.path(), work.path(), args);
        dx_test_git::init_branch(work.path(), work.path(), "topic");
        drop(git(&["commit", "-q", "--allow-empty", "-m", "base"]));
        let base = git(&["rev-parse", "HEAD"]);
        drop(git(&["commit", "-q", "--allow-empty", "-m", "merge"]));
        drop(run("DX_PIN_BASE_SH", &work));
        assert_eq!(git(&["rev-parse", "origin/HEAD"]), base);
        assert_eq!(
            git(&["symbolic-ref", "refs/remotes/origin/HEAD"]),
            "refs/remotes/origin/main"
        );
    }

    #[test]
    fn the_server_logs_leave_out_the_rest_of_the_output_base() {
        let work = dx_test_scratch::tempdir("server-logs");
        let base = work.path().join("base");
        for file in ["server/jvm.out", "java.log.1", "command.log"] {
            dx_test_scratch::write_file(&base, file, file);
        }
        dx_test_scratch::write_file(
            work.path(),
            "temp/dx-output-base",
            &format!("{}\n", base.display()),
        );
        drop(run("DX_SERVER_LOGS_SH", &work));
        let logs = work.path().join("temp/bazel-server-logs");
        assert_eq!(dx_testing::read(&logs.join("jvm.out")), "server/jvm.out");
        assert_eq!(dx_testing::read(&logs.join("java.log.1")), "java.log.1");
        assert!(!logs.join("command.log").exists());
    }

    #[test]
    fn the_test_logs_keep_their_package_paths() {
        let work = dx_test_scratch::tempdir("test-logs");
        for file in [
            "real/a/b c/test.log",
            "real/a/b c/test.xml",
            "real/a/b c/test.outputs/test.log",
        ] {
            dx_test_scratch::write_file(work.path(), file, "log");
        }
        std::os::unix::fs::symlink("real", work.path().join("bazel-testlogs"))
            .expect("link the test logs");
        assert_eq!(run("DX_TEST_LOGS_SH", &work), "");
        let logs = work.path().join("temp/test-logs/a/b c");
        assert_eq!(dx_testing::read(&logs.join("test.log")), "log");
        assert!(!logs.join("test.xml").exists());
        assert!(!logs.join("test.outputs").exists());
    }

    #[test]
    fn a_job_without_test_logs_says_so_in_one_line() {
        let work = dx_test_scratch::tempdir("no-test-logs");
        assert_eq!(run("DX_TEST_LOGS_SH", &work).lines().count(), 1);
        dx_test_scratch::write_file(work.path(), "bazel-testlogs/a/test.xml", "xml");
        assert_eq!(run("DX_TEST_LOGS_SH", &work).lines().count(), 1);
    }
}
