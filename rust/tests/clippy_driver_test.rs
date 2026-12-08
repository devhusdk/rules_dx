//! The clippy driver test crate.
#[cfg(test)]
mod tests {
    use std::env;

    #[test]
    fn the_toolchain_clippy_driver_loads_the_compiler_libraries() {
        let key = env::var("CLIPPY_DRIVER").expect("CLIPPY_DRIVER must be set");
        let driver = dx_testing::rlocation(&key).expect("clippy-driver must resolve from runfiles");
        let run = dx_testing::run(&driver, &["--version"], &[]).expect("clippy-driver must start");
        assert_eq!(run.status.code(), Some(0i32), "stderr:\n{}", run.stderr);
        assert!(run.stdout.starts_with("clippy "), "stdout:\n{}", run.stdout);
    }
}
