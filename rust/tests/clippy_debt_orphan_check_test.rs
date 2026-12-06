//! The clippy debt orphan check test crate.
#[cfg(test)]
mod tests {
    use std::env;

    const LEDGER: &str =
        "{\"linux_x86_64\": {\"kept\": {\"clippy::panic\": 1}, \"gone\": {\"clippy::panic\": 2}}}";

    fn check(name: &str, ledger: &str, tests: &str) -> dx_testing::Run {
        let key = env::var("DX_CLIPPY_FINDINGS").expect("DX_CLIPPY_FINDINGS must be set");
        let binary = dx_testing::rlocation(&key).expect("the checker must resolve from runfiles");
        let dir = dx_testing::scratch_dir(name);
        let ledger_file = dir.join("clippy_debt.json");
        let tests_file = dir.join("tests.txt");
        dx_testing::write(&ledger_file, ledger);
        dx_testing::write(&tests_file, tests);
        let ledger_arg = dx_testing::path_text(&ledger_file);
        let tests_arg = dx_testing::path_text(&tests_file);
        dx_testing::run(
            &binary,
            &["--orphans", "pkg", ledger_arg.as_str(), tests_arg.as_str()],
            &[],
        )
        .expect("the checker must start")
    }

    #[test]
    fn a_ledger_that_names_a_missing_target_fails() {
        let run = check(
            "missing",
            LEDGER,
            "//pkg:kept_lint_test\n//pkg:other_lint_test\n",
        );
        assert_eq!(run.status.code(), Some(1i32), "stderr:\n{}", run.stderr);
        assert!(
            run.stderr.contains(
                "pkg/clippy_debt.json names gone, which has no lint test //pkg:gone_lint_test"
            ),
            "stderr:\n{}",
            run.stderr
        );
        assert!(
            !run.stderr.contains("names kept"),
            "stderr:\n{}",
            run.stderr
        );
    }

    #[test]
    fn a_ledger_whose_targets_all_exist_passes() {
        let run = check(
            "present",
            LEDGER,
            "//pkg:kept_lint_test\n//pkg:gone_lint_test\n",
        );
        assert_eq!(run.status.code(), Some(0i32), "stderr:\n{}", run.stderr);
    }
}
