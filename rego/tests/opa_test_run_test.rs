#[cfg(test)]
mod tests {

    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::Command;
    use std::{env, fs};

    fn run(name: &str, filter: Option<&str>) -> (i32, String) {
        run_covering(name, filter, None)
    }

    fn run_covering(name: &str, filter: Option<&str>, coverage: Option<&Path>) -> (i32, String) {
        run_with(name, filter, coverage, None)
    }

    fn run_with(
        name: &str,
        filter: Option<&str>,
        coverage: Option<&Path>,
        outputs: Option<&Path>,
    ) -> (i32, String) {
        let exe = dx_testing::rlocation(&env::var(format!("{name}_EXE")).expect("executable key"))
            .expect("executable in the runfiles");
        let key = env::var(format!("{name}_MANIFEST")).expect("manifest key");
        let scratch =
            dx_test_scratch::scratch(&format!("opa_run_{name}_{}", filter.unwrap_or("all")))
                .unwrap();
        let mut command = Command::new(exe);
        let armed = command
            .env("TEST_TMPDIR", scratch.path())
            .env("DX_REGO_TEST_MANIFEST", key)
            .env("DX_RUNTIME_TOOL", "opa_test")
            .env_remove("TESTBRIDGE_TEST_ONLY")
            .env_remove("COVERAGE_DIR")
            .env_remove("DX_REGO_TEST_COVERAGE")
            .env_remove("DX_BENCH")
            .envs(outputs.map(|dir| ("TEST_UNDECLARED_OUTPUTS_DIR", dir)))
            .envs(outputs.map(|_| ("DX_BENCH", "1")))
            .envs(coverage.map(|dir| ("COVERAGE_DIR", dir)))
            .envs(coverage.map(|_| ("DX_REGO_TEST_COVERAGE", "1")));
        let selected = if let Some(only) = filter {
            armed.env("TESTBRIDGE_TEST_ONLY", only)
        } else {
            armed
        };
        let output = selected.run_output().expect("run rego_test");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        (output.status.code().expect("exit code"), text)
    }

    #[test]
    fn passing_target_exits_zero() {
        let (code, text) = run("PASS", None);
        assert_eq!(code, 0i32, "{text}");
    }

    #[test]
    fn a_bench_target_writes_its_timings_under_dx_bench() {
        let dir = dx_test_scratch::scratch("opa_run_bench").unwrap();
        let (code, text) = run_with("BENCH", None, None, Some(dir.path()));
        assert_eq!(code, 0i32, "{text}");
        let report = fs::read_to_string(dir.path().join("dx-bench.json")).expect("bench report");
        let report: serde_json::Value = serde_json::from_str(&report).expect("JSON");
        assert_eq!(report["schema"], "dx-bench/v1");
        assert_eq!(
            report["results"][2]["name"],
            "data.bench_test.test_sum ns/op"
        );
    }

    #[test]
    fn a_bench_target_only_tests_outside_dx_bench() {
        let (code, text) = run("BENCH", None);
        assert_eq!(code, 0i32, "{text}");
        assert!(text.contains("PASS: 1/1"), "{text}");
    }

    #[test]
    fn filter_selects_one_rule() {
        let (code, text) = run("PASS", Some("test_data"));
        assert_eq!(code, 0i32, "{text}");
        assert!(!text.contains("test_value"), "{text}");
    }

    #[test]
    fn failing_target_exits_two_and_names_the_rule() {
        let (code, text) = run("FAIL", None);
        assert_eq!(code, 2i32, "{text}");
        assert!(text.contains("test_always_fails"), "{text}");
    }

    #[test]
    fn coverage_reports_the_lines_of_the_library_under_test() {
        let dir = dx_test_scratch::scratch("opa_run_coverage").unwrap();
        let (code, text) = run_covering("PASS", None, Some(dir.path()));
        assert_eq!(code, 0i32, "{text}");
        let report = fs::read_to_string(dir.path().join("rego.dat")).expect("lcov report");
        let record = report
            .split("end_of_record")
            .find(|record| record.contains("fixtures/policy/app/app.rego"))
            .expect("a record for the library");
        assert!(record.contains(",1\n"), "{report}");
    }

    #[test]
    fn target_without_tests_exits_one() {
        let (code, text) = run("EMPTY", None);
        assert_eq!(code, 1i32, "{text}");
    }
}
