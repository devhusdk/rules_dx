#[cfg(test)]
mod tests {
    use std::fs;

    use dx_testing::{env_file, env_text};
    use dx_testing_image::consumer_archive::{GccArchive, assert_gcc_archive, unpack};

    const LIBSTDCXX: [&str; 3] = ["gcc_linux_libstdcxx", "16.2.0", "app_local"];

    fn glibc(floor: &str) -> [&str; 3] {
        ["gcc_linux_glibc", floor, "os_supplied"]
    }

    #[test]
    fn gcc_archive_runs_on_a_clean_environment_without_toolchain_files() {
        let floor = env_text("GLIBC_FLOOR");
        assert_gcc_archive(
            &env_file("ARCHIVE_C"),
            &GccArchive {
                scratch_prefix: "gcc-archive",
                members: &["IDENTITY.txt", "NOTICE", "hello_gcc"],
                app: "hello_gcc",
                machine: "x86_64",
                runtimes: &[glibc(&floor)],
                shipped_libs: &[],
                stdout: "hello from c",
            },
        );
    }

    #[test]
    fn dynamic_libstdcxx_app_ships_its_runtime_and_runs_from_the_archive() {
        let floor = env_text("GLIBC_FLOOR");
        assert_gcc_archive(
            &env_file("ARCHIVE_CXX"),
            &GccArchive {
                scratch_prefix: "gcc-libstdcxx-archive",
                members: &[
                    "IDENTITY.txt",
                    "NOTICE",
                    "hello_cxx_gcc",
                    "libgcc_s.so.1",
                    "libstdc++.so.6",
                    "notices/gcc_linux_libstdcxx",
                ],
                app: "hello_cxx_gcc",
                machine: "x86_64",
                runtimes: &[glibc(&floor), LIBSTDCXX],
                shipped_libs: &["libstdc++.so.6", "libgcc_s.so.1"],
                stdout: "hello from c++",
            },
        );
    }

    #[test]
    fn libstdcxx_notice_carries_the_gcc_runtime_exception_and_the_gpl() {
        let unpacked = unpack(&env_file("ARCHIVE_CXX"), "gcc-libstdcxx-notice");
        let notice = fs::read_to_string(unpacked.dir.join("notices/gcc_linux_libstdcxx"))
            .expect("read the shipped notice");
        for var in ["GCC_RUNTIME_EXCEPTION", "GCC_COPYING3"] {
            let text = fs::read_to_string(env_file(var)).expect("read the license text");
            assert!(notice.contains(&text), "the notice lacks the text of {var}");
        }
    }
}
