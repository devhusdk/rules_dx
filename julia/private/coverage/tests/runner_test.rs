#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;

    #[test]
    fn a_test_that_a_signal_kills_fails_with_the_signal() {
        let scratch = dx_test_scratch::tempdir("julia-coverage");
        let config = scratch.path().join("coverage.cfg");
        let upstream = dx_testing::env_file("ABORTED");
        dx_testing::write(
            &config,
            format!("workspace\t_main\nupstream\t{}\n", upstream.display()),
        );
        let runner = dx_testing::env_file("RUNNER");
        let mut command = dx_testing::command_for(&runner, &[]).expect("command is built");
        let output = command
            .env("COVERAGE_DIR", scratch.path())
            .env("DX_JULIA_COVERAGE_CONFIG", &config)
            .run_output()
            .expect("the runner starts");
        assert!(
            scratch.path().join("julia.dat").exists(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            output.status.code(),
            Some(if cfg!(windows) { 1 } else { 128 + 6 })
        );
    }
}
