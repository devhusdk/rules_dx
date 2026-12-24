#[cfg(test)]
mod tests {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle as _;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::{env, fs};

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operations: u64,
        other: [u64; 5],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessIoCounters(process: *mut c_void, counters: *mut IoCounters) -> i32;
    }

    fn launcher_reads(manifest: &str) -> u64 {
        let mut launcher = Command::new(dx_testing::env_rlocation("DX_PROGRAM"))
            .env("RUNFILES_MANIFEST_FILE", manifest)
            .stdout(Stdio::null())
            .spawn()
            .expect("start the program");
        assert!(launcher.wait().expect("wait for the program").success());
        let mut counters = IoCounters::default();
        assert_ne!(unsafe { GetProcessIoCounters(launcher.as_raw_handle().cast(), &mut counters) }, 0);
        counters.read_operations
    }

    #[test]
    fn a_start_reads_the_launcher_about_once_per_line() {
        let reads = launcher_reads(&env::var("RUNFILES_MANIFEST_FILE").expect("a runfiles manifest"));
        assert!(reads < 300, "cmd.exe made {reads} reads");
    }

    #[test]
    fn a_file_below_a_listed_directory_is_found() {
        let manifest = fs::read_to_string(env::var("RUNFILES_MANIFEST_FILE").expect("a runfiles manifest")).expect("read the manifest");
        let mut moved = 0;
        let lines: Vec<String> = manifest
            .lines()
            .map(|line| match line.split_once(' ') {
                Some((name, file)) if name.contains("/entrypoint_cache_test") && name.ends_with("config.toml") => {
                    moved += 1;
                    let (directory, _) = name.rsplit_once('/').expect("a directory");
                    format!("{directory} {}", Path::new(file).parent().expect("a directory").display())
                }
                _ => line.to_owned(),
            })
            .collect();
        assert_eq!(moved, 1);
        let changed = Path::new(&env::var("TEST_TMPDIR").expect("TEST_TMPDIR")).join("listed directory");
        fs::write(&changed, lines.join("\n") + "\n").expect("write the manifest");
        launcher_reads(changed.to_str().expect("a UTF-8 path"));
    }
}
