#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::process::Command;

    const SLOW: &str = r#"{"results":[
        {"target":"//a:fast","outcome":"passed","shard":1,"duration_millis":1500,"size":"small","timeout_seconds":60},
        {"target":"//a:slow","outcome":"passed","shard":2,"duration_millis":90250,"size":"large","timeout_seconds":900,"cached":true}
    ]}"#;
    const OTHER: &str = r#"{"results":[
        {"target":"//b:mid","outcome":"passed","shard":1,"duration_millis":4000},
        {"target":"//b:unbuilt","outcome":"failed_to_build"}
    ]}"#;

    fn summary(dir: &std::path::Path, count: &str) -> String {
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_TEST_TIMINGS_SCRIPT"))
            .arg(dir)
            .arg(count)
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .run_output()
            .expect("run test_timings.sh");
        dx_testing::assert_success(&done);
        String::from_utf8(done.stdout).expect("utf-8 summary")
    }

    #[test]
    fn ranks_the_slowest_results_across_files_with_their_metadata() {
        let dir = dx_test_scratch::tempdir("test-timings");
        fs::write(dir.path().join("results.json"), SLOW).expect("write results");
        fs::write(dir.path().join("results.coverage.json"), OTHER).expect("write coverage");
        let text = summary(dir.path(), "2");
        let rows: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("| `"))
            .collect();
        assert_eq!(
            rows,
            [
                "| `//a:slow` | 90.25 | 2 | large | 900 | true |",
                "| `//b:mid` | 4 | 1 | - | - | false |",
            ]
        );
    }

    #[test]
    fn says_so_when_no_results_were_written() {
        let dir = dx_test_scratch::tempdir("test-timings-empty");
        let text = summary(dir.path(), "25");
        assert!(text.contains("No test results were written."), "{text}");
    }
}
