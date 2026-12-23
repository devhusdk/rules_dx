#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    #[cfg(unix)]
    fn place(from: &Path, to: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(from, to)
    }

    #[cfg(windows)]
    fn place(from: &Path, to: &Path) -> io::Result<()> {
        fs::copy(from, to).map(|_bytes| ())
    }

    fn runfile(var: &str) -> PathBuf {
        let key = env::var(var).expect("the runfile variable must be set");
        dx_testing::rlocation(&key).expect("the tool must resolve from runfiles")
    }

    fn metadata_of_a_checkout() -> Vec<u8> {
        let (_dir, root) = dx_testing::canonical_tempdir("clippy_config_remap");
        let config = root.join("clippy.toml");
        let execroot = root.join("execroot");
        fs::create_dir_all(execroot.join("config")).expect("create the execroot");
        fs::write(&config, "too-many-arguments-threshold = 9\n").expect("write the config");
        place(&config, &execroot.join("config/clippy.toml")).expect("place the config");
        fs::write(
            execroot.join("lib.rs"),
            "#![feature(no_core)]\n#![no_core]\n",
        )
        .expect("write the crate");
        let driver = runfile("CLIPPY_DRIVER");
        let mut command = dx_testing::command_for(
            &runfile("PROCESS_WRAPPER"),
            &[
                ("CLIPPY_CONF_DIR", "${pwd}/config"),
                ("RUSTC_BOOTSTRAP", "1"),
            ],
        )
        .expect("the process wrapper must resolve");
        let run = dx_testing::run_command(
            command
                .current_dir(&execroot)
                .args(["--subst", "pwd=${pwd}"])
                .args(["--remap-canonical-path", "config/clippy.toml", "--"])
                .arg(driver)
                .args(["rustc", "lib.rs", "--crate-type=lib"])
                .args(["--emit=metadata=lib.rmeta", "--remap-path-prefix=${pwd}=."]),
        )
        .expect("the process wrapper must start");
        assert_eq!(run.status.code(), Some(0i32), "stderr:\n{}", run.stderr);
        fs::read(execroot.join("lib.rmeta")).expect("read the metadata")
    }

    #[test]
    fn clippy_metadata_does_not_depend_on_where_the_config_is_stored() {
        assert!(
            metadata_of_a_checkout() == metadata_of_a_checkout(),
            "the metadata of the same crate and config differs between two checkouts"
        );
    }
}
