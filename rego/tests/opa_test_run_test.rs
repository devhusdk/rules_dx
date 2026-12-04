<<<<<<< HEAD
//! `opa_test` runs passing, failing and empty rego targets.
=======
//! Runs rego_test targets and checks exit codes and output.
>>>>>>> origin/main
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
<<<<<<< HEAD
    use std::env;
    use std::process::Command;

=======

    use std::env;
    use std::process::Command;

>>>>>>> origin/main
    fn run(name: &str, filter: Option<&str>) -> (i32, String) {
        let exe = env::var(format!("{name}_EXE")).expect("executable path");
        let key = env::var(format!("{name}_MANIFEST")).expect("manifest key");
        let scratch =
            dx_test_scratch::scratch(&format!("opa_run_{name}_{}", filter.unwrap_or("all")))
                .unwrap();
        let mut command = Command::new(exe);
<<<<<<< HEAD
        let base = command
=======
        let armed = command
>>>>>>> origin/main
            .env("TEST_TMPDIR", scratch.path())
            .env("DX_REGO_TEST_MANIFEST", key)
            .env("DX_RUNTIME_TOOL", "opa_test")
            .env_remove("TESTBRIDGE_TEST_ONLY");
<<<<<<< HEAD
        let configured = if let Some(only) = filter {
            base.env("TESTBRIDGE_TEST_ONLY", only)
        } else {
            base
        };
        let output = configured.output().expect("run rego_test");
=======
        let selected = if let Some(only) = filter {
            armed.env("TESTBRIDGE_TEST_ONLY", only)
        } else {
            armed
        };
        let output = selected.output().expect("run rego_test");
>>>>>>> origin/main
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
        assert_eq!(code, 0_i32, "{text}");
    }

    #[test]
    fn filter_selects_one_rule() {
        let (code, text) = run("PASS", Some("test_data"));
        assert_eq!(code, 0_i32, "{text}");
        assert!(!text.contains("test_value"), "{text}");
    }

    #[test]
    fn failing_target_exits_two_and_names_the_rule() {
        let (code, text) = run("FAIL", None);
        assert_eq!(code, 2_i32, "{text}");
        assert!(text.contains("test_always_fails"), "{text}");
    }

    #[test]
    fn target_without_tests_exits_one() {
        let (code, text) = run("EMPTY", None);
        assert_eq!(code, 1_i32, "{text}");
    }
}
