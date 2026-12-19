#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::path::{self, Path};
    use std::process::Command;

    fn assert_passes_the_status(coverage: Option<&Path>) {
        let collect = path::absolute(dx_testing::env_file("DX_COLLECT")).expect("collect resolves");
        let mut command = Command::new(&collect);
        let _configured = command
            .env(
                "DX_BISECT_UPSTREAM",
                dx_testing::env_text("DX_COLLECT_UPSTREAM"),
            )
            .env_remove("COVERAGE_DIR");
        if let Some(dir) = coverage {
            let _covered = command.env("COVERAGE_DIR", dir);
        }
        let output = command
            .run_output()
            .unwrap_or_else(|error| panic!("{}: {error}", collect.display()));
        assert_eq!(
            output.status.code(),
            Some(3i32),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn collect_passes_the_upstream_status_without_coverage() {
        assert_passes_the_status(None);
    }

    #[test]
    fn collect_passes_the_upstream_status_with_no_data() {
        let coverage = dx_testing::scratch_dir("collect_test").join("cov");
        assert_passes_the_status(Some(&coverage));
    }
}
