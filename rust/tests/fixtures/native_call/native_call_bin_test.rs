//! Runs the `native_call` binary and checks its output.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::path::PathBuf;
    use std::process::Command;

    #[test]
    fn binary_linked_with_cc_library_prints_sum() {
        let bin = PathBuf::from(env::var("NATIVE_CALL_BIN").unwrap());
        let output = Command::new(&bin)
            .run_output()
            .expect("run native_call_bin");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "5");
    }
}
