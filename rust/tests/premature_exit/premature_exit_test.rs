#[cfg(test)]
mod tests {
    use dx_testing::env_rlocation;
    use std::env;
    use std::process::Command;

    fn bazel_passes(exit_early: bool) -> bool {
        let work = dx_test_scratch::tempdir("premature_exit");
        let file = work.path().join("exited_prematurely");
        let args = env::var("SUBJECT_ARGS").unwrap_or_default();
        let status = Command::new(env_rlocation("SUBJECT"))
            .args(args.split_whitespace())
            .env("TEST_PREMATURE_EXIT_FILE", &file)
            .env_remove("TESTBRIDGE_TEST_ONLY")
            .env_remove("XML_OUTPUT_FILE")
            .envs(exit_early.then_some(("EXIT_EARLY", "1")))
            .status()
            .expect("run the subject");
        status.success() && !file.exists()
    }

    #[test]
    fn a_suite_that_ends_passes() {
        assert!(bazel_passes(false));
    }

    #[test]
    fn a_suite_that_exits_early_fails() {
        assert!(!bazel_passes(true));
    }
}
