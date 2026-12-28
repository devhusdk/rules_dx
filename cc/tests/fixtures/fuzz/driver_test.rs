#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::stderr;
    use std::process::Command;

    #[test]
    fn refuses_to_pass_a_corpus_directory_or_a_time_budget_as_fuzzed() {
        let directory = std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR");
        for argument in [directory.as_str(), "-max_total_time=1"] {
            let refused = Command::new(dx_testing::env_file("DRIVEN"))
                .arg(argument)
                .arg("-runs=1")
                .run_output()
                .expect("driver starts");
            assert_eq!(refused.status.code(), Some(1), "{argument}");
            assert!(
                stderr(&refused).contains("links no libFuzzer"),
                "{argument}"
            );
        }
    }
}
