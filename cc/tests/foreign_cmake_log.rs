//! Crate root.

#[cfg(test)]
mod tests {
    use dx_testing::{assert_no_host_compiler, env_file_ending, read};

    fn read_log(var: &str, name: &str) -> String {
        read(&env_file_ending(var, name))
    }

    fn log() -> String {
        read_log("DX_FOREIGN_CMAKE_LOG", "CMake.log")
    }

    fn gcc_log() -> String {
        read_log("DX_FOREIGN_CMAKE_LOG_GCC", "gcc_configure.log")
    }

    #[test]
    fn configure_uses_the_selected_clang() {
        assert!(log().contains("The C compiler identification is Clang"));
    }

    #[test]
    fn configured_flags_reach_the_compiler() {
        assert!(log().contains("DX_FOREIGN_CMAKE_FLAG"));
    }

    #[test]
    fn no_host_compiler_is_used() {
        assert_no_host_compiler(&log());
    }

    #[test]
    fn configure_uses_the_provisioned_gcc() {
        let log = gcc_log();
        assert!(log.contains("The C compiler identification is GNU"));
        assert!(log.contains("DX_FOREIGN_CMAKE_FLAG"));
        assert_no_host_compiler(&log);
    }

    #[test]
    fn the_gcc_archive_is_deterministic() {
        assert!(gcc_log().contains("/ar qcD libz.a "));
    }

    #[test]
    fn switching_compiler_reconfigures() {
        let (clang, gcc) = (log(), gcc_log());
        assert_ne!(clang, gcc);
        assert!(clang.contains("Clang") && !clang.contains("identification is GNU"));
        for log in [clang, gcc] {
            assert!(!log.contains("Reusing"));
        }
    }

    #[test]
    fn the_generated_zconf_header_is_installed() {
        let path = env_file_ending("DX_FOREIGN_CMAKE_INCLUDE", "include").join("zconf.h");
        let text = read(&path);
        assert!(text.lines().any(|line| line == "#define HAVE_UNISTD_H 1"));
        assert!(text.lines().any(|line| line == "/* #undef Z_PREFIX */"));
        assert!(!text.contains("#cmakedefine"));
    }
}
