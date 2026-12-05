//! Crate root.

#[cfg(test)]
mod tests {
    use dx_testing::{assert_no_host_compiler, env_file, env_file_ending, read};

    fn log() -> String {
        read(&env_file_ending("DX_FOREIGN_CMAKE_CROSS_LOG", "CMake.log"))
    }

    #[test]
    fn compiles_for_the_arm64_target() {
        assert!(log().contains("-target aarch64-linux-gnu"));
    }

    #[test]
    fn configure_runs_no_target_binary() {
        let log = log();
        assert!(log.contains("Check for working C compiler:"));
        assert!(log.contains("- skipped"));
        assert!(!log.contains("try_run"));
    }

    #[test]
    fn configure_is_a_cross_compile() {
        let log = log();
        let line = log
            .lines()
            .find(|line| line.contains("CMAKE_CROSSCOMPILING") && line.contains("TRUE"))
            .unwrap_or_else(|| panic!("no CMAKE_CROSSCOMPILING TRUE in log"));
        assert!(!line.contains("FALSE"));
    }

    #[test]
    fn no_host_compiler_is_used() {
        assert_no_host_compiler(&log());
    }

    #[test]
    fn x86_64_link_rejects_arm64_archive() {
        let log = read(&env_file("DX_FOREIGN_CMAKE_WRONG_ARCH_LINK"));
        assert!(log.contains("is incompatible with elf_x86_64"), "{log}");
        assert!(log.contains("libz.a("), "{log}");
        let exit = log
            .lines()
            .find_map(|line| line.strip_prefix("exit="))
            .unwrap_or_else(|| panic!("no exit line in {log}"));
        assert_ne!(exit, "0", "{log}");
    }
}
