//! Runs the `native_call` binary and checks its output.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::process::Command;

    #[test]
    fn binary_linked_with_cc_library_prints_sum() {
        let bin = dx_testing::env_file("NATIVE_CALL_BIN");
        let output = Command::new(&bin)
            .run_output()
            .expect("run native_call_bin");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "5");
    }
}
