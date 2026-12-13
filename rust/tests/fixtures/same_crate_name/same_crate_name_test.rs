#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::process::Command;

    fn stdout(var: &str) -> String {
        let output = Command::new(dx_testing::env_file(var))
            .run_output()
            .expect(var);
        assert!(output.status.success(), "{var}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    #[test]
    fn both_binaries_run() {
        assert_eq!(stdout("SAME_CRATE_FIRST"), "first");
        assert_eq!(stdout("SAME_CRATE_SECOND"), "second");
    }
}
