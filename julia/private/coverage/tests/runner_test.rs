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

    #[test]
    fn counts_beside_a_source_named_with_forward_slashes_are_reported() {
        let scratch = dx_test_scratch::tempdir("julia-coverage");
        let workspace = scratch.path().to_string_lossy().replace('\\', "/");
        let config = scratch.path().join("coverage.cfg");
        let upstream = dx_testing::env_file("ABORTED");
        dx_testing::write(
            &config,
            format!(
                "workspace\t{workspace}\nupstream\t{}\nsource\tpkg/hit.jl\n",
                upstream.display()
            ),
        );
        dx_testing::write(&scratch.path().join("pkg/hit.jl"), "one() = 1\n");
        dx_testing::write(
            &scratch.path().join("pkg/hit.jl.7.cov"),
            "        3 one() = 1\n",
        );
        let runner = dx_testing::env_file("RUNNER");
        let mut command = dx_testing::command_for(&runner, &[]).expect("command is built");
        let output = command
            .env("COVERAGE_DIR", scratch.path())
            .env("DX_JULIA_COVERAGE_CONFIG", &config)
            .run_output()
            .expect("the runner starts");
        let report = dx_testing::read(&scratch.path().join("julia.dat"));
        assert!(
            report.contains("DA:1,3"),
            "{report}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
