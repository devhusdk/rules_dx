#[cfg(test)]
mod tests {
    use std::path::{self, Path};
    use std::process::{Command, Output};

    use dx_testing::CommandExt as _;

    const CLOVER: &str = r#"<coverage><project><file name="/w/a.php"><line num="3" type="stmt" count="2"/></file></project></coverage>"#;

    fn run(tool: Option<&str>, dir: &Path, args: &[&str]) -> Output {
        let binary =
            path::absolute(dx_testing::env_file("DX_RUNTIME")).expect("the runtime path resolves");
        Command::new(binary)
            .env_remove("DX_RUNTIME_TOOL")
            .envs(tool.map(|name| ("DX_RUNTIME_TOOL", name)))
            .current_dir(dir)
            .args(args)
            .run_output()
            .expect("the runtime binary runs")
    }

    #[test]
    fn a_failure_exits_with_its_code_and_says_what_was_wanted() {
        let scratch = dx_test_scratch::tempdir("dx_runtime_failures");
        let dir = scratch.path();
        dx_testing::write(&dir.join("bad.xml"), "<coverage>");
        for (tool, args, code, message) in [
            (
                None,
                &[][..],
                2,
                "dx-runtime: DX_RUNTIME_TOOL is not set; want one of android_ops, ",
            ),
            (
                Some("my_rego_test"),
                &[],
                2,
                "dx-runtime: unknown DX_RUNTIME_TOOL=my_rego_test; want one of android_ops, ",
            ),
            (Some("to_lcov"), &[], 2, "dx: usage: to_lcov --from "),
            (
                Some("to_lcov"),
                &["--from", "jacoco", "bad.xml", "out"],
                2,
                "dx: unknown --from jacoco; want clover or cobertura",
            ),
            (
                Some("to_lcov"),
                &["--from", "clover", "bad.xml", "out"],
                1,
                "dx: malformed Clover report: no file elements",
            ),
            (
                Some("to_lcov"),
                &["--from", "clover", "missing.xml", "out"],
                36,
                "dx: cannot read missing.xml: ",
            ),
        ] {
            let output = run(tool, dir, args);
            dx_testing::assert_exit_code(&output, code);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.starts_with(message), "{tool:?} {args:?}: {stderr}");
            assert!(output.stdout.is_empty(), "{tool:?} {args:?}");
            assert!(!dir.join("out").exists(), "{tool:?} {args:?}");
        }
    }

    #[test]
    fn to_lcov_writes_the_converted_report() {
        let scratch = dx_test_scratch::tempdir("dx_runtime_to_lcov");
        let dir = scratch.path();
        dx_testing::write(&dir.join("clover.xml"), CLOVER);
        let output = run(
            Some("to_lcov"),
            dir,
            &["--from", "clover", "clover.xml", "coverage.dat"],
        );
        dx_testing::assert_success(&output);
        assert_eq!(
            dx_testing::read(&dir.join("coverage.dat")),
            "SF:/w/a.php\nDA:3,2\nLF:1\nLH:1\nend_of_record\n"
        );
    }
}
