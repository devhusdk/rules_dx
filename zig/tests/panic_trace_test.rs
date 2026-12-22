#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::stderr;
    use std::process::Command;

    #[test]
    fn optimized_panic_names_the_function() {
        let run = Command::new(dx_testing::env_file("PANICS_BIN"))
            .run_output()
            .expect("binary runs");
        assert!(!run.status.success(), "a panic must not exit 0");
        assert!(
            stderr(&run).contains("openVault"),
            "the trace does not name the function that panicked: {}",
            stderr(&run)
        );
    }
}
