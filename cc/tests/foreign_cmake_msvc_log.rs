//! Tests the log of the foreign `CMake` build under `MSVC`.

#[cfg(test)]
mod tests {
    use dx_testing::{env_file_ending, read};

    fn log() -> String {
        read(&env_file_ending("DX_FOREIGN_CMAKE_MSVC_LOG", "CMake.log"))
    }

    #[test]
    fn configure_uses_msvc() {
        assert!(log().contains("The C compiler identification is MSVC"));
    }

    #[test]
    fn ninja_generator_is_used() {
        let log = log();
        assert!(!log.contains("Visual Studio 1"));
        assert!(log.to_lowercase().contains("ninja"));
    }

    #[test]
    fn crt_flag_matches_the_toolchain() {
        let log = log();
        assert!(log.contains("/MD"));
        assert!(!log.contains("/MT "));
    }
}
