#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::path::{self, Path};
    use std::process::Command;

    fn launch(coverage: Option<&Path>) -> dx_testing::Run {
        let launcher =
            path::absolute(dx_testing::env_file("DX_RUNTIME")).expect("the launcher path resolves");
        let mut envs = vec![
            (
                "DX_LLVM_SYMBOLIZER",
                dx_testing::env_text("DX_LLVM_SYMBOLIZER"),
            ),
            ("DX_RUNTIME_TOOL", "sancov".to_owned()),
            (
                "DX_SANCOV_SOURCES",
                dx_testing::env_text("DX_SANCOV_SOURCES"),
            ),
            (
                "DX_SANCOV_UPSTREAM",
                dx_testing::env_text("DX_SANCOV_UPSTREAM"),
            ),
        ];
        if let Some(dir) = coverage {
            envs.push(("COVERAGE_DIR", dx_testing::path_text(dir)));
        }
        dx_testing::run_command(
            Command::new(&launcher)
                .env_remove("COVERAGE_DIR")
                .envs(envs),
            Duration::from_secs(120),
        )
        .expect("the launcher runs")
    }

    #[test]
    fn writes_lcov_with_every_greet_line_run() {
        let scratch = dx_test_scratch::tempdir("sancov_coverage");
        let dir = scratch.path();
        let run = launch(Some(dir));
        assert!(run.status.success(), "launcher failed:\n{}", run.combined());
        let report = dx_testing::read(&dir.join("sancov.dat"));
        assert!(
            report.starts_with("SF:zig/tests/conformance/greet.zig\n"),
            "{report}"
        );
        let lines: Vec<&str> = report
            .lines()
            .filter(|line| line.starts_with("DA:"))
            .collect();
        assert!(!lines.is_empty(), "{report}");
        assert!(lines.iter().all(|line| !line.ends_with(",0")), "{report}");
        assert_eq!(report.matches("SF:").count(), 1, "{report}");
    }

    #[test]
    fn only_runs_the_test_without_coverage_dir() {
        let run = launch(None);
        assert!(run.status.success(), "launcher failed:\n{}", run.combined());
        assert!(run.stderr.contains("greets...OK"), "{}", run.combined());
    }
}
