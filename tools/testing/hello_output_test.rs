//! Hello output test.
#[cfg(test)]
mod tests {

    use std::env;

    #[test]
    fn hello_output_matches_fixture() {
        let rel = env::var("DX_HELLO_BIN").expect("DX_HELLO_BIN must name the fixture binary");
        let expected =
            env::var("DX_HELLO_EXPECTED").expect("DX_HELLO_EXPECTED must hold the fixture output");
        let expected_code: i32 = env::var("DX_HELLO_EXPECTED_CODE")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0i32);
        let binary = dx_testing::resolve_runfiles(&rel);
        let run = dx_testing::run(&binary, &[], &[]).expect("fixture binary must execute");
        assert_eq!(
            run.status.code(),
            Some(expected_code),
            "unexpected exit code for {}",
            binary.display()
        );
        let stdout = run.stdout.replace("\r\n", "\n");
        let actual = stdout.trim_end_matches('\n');
        assert_eq!(actual, expected, "unexpected hello output");
    }
}
