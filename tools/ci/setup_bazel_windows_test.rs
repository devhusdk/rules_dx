#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use std::process::Command;

    fn script() -> PathBuf {
        dx_testing::env_file("DX_SETUP_WINDOWS_SH")
    }

    fn fake_cygpath(bin: &Path) {
        fs::create_dir_all(bin).expect("bin dir");
        dx_testing::executable_script(
            &bin.join("cygpath"),
            "#!/bin/sh\nshift\nprintf '%s\\n' \"$1\"\n",
        );
    }

    #[test]
    fn the_test_path_does_not_depend_on_the_host() {
        for (shell, system) in [
            ("C:\\Program Files\\Git\\usr\\bin\\bash.exe", "C:\\Windows"),
            ("D:\\tools\\git\\usr\\bin\\bash.exe", "D:\\WINNT"),
        ] {
            let scratch = dx_test_scratch::tempdir("setup_windows_path");
            let work = scratch.path();
            let mounts = work.join("mounts");
            let git = mounts.join("c/Program Files/Git/cmd");
            fs::create_dir_all(&git).expect("git dir");
            fs::write(git.join("git.exe"), "").expect("git.exe");
            let bin = work.join("bin");
            fake_cygpath(&bin);
            let done = Command::new("bash")
                .arg(script())
                .current_dir(work)
                .env_clear()
                .env("PATH", dx_testing::path_with_system_tools(&bin))
                .env("BAZEL_SH", shell)
                .env("SYSTEMROOT", system)
                .env("DX_WINDOWS_MOUNTS", &mounts)
                .env("GITHUB_ENV", work.join("github_env"))
                .run_output()
                .expect("run bash");
            dx_testing::assert_success(&done);
            assert!(
                !work.join("user.bazelrc").exists(),
                "Bazel flags from the host at {shell} change every test's cache key"
            );
            let env = fs::read_to_string(work.join("github_env")).expect("github_env");
            assert_eq!(env, "BAZEL_SH=C:/Program Files/Git/usr/bin/bash.exe\n");
        }
    }
}
