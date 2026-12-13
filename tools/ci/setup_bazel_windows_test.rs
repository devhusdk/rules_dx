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
        let mut seen = Vec::new();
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
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("BAZEL_SH", shell)
                .env("SYSTEMROOT", system)
                .env("DX_WINDOWS_MOUNTS", &mounts)
                .env("GITHUB_ENV", work.join("github_env"))
                .run_output()
                .expect("run bash");
            dx_testing::assert_success(&done);
            let rc = fs::read_to_string(work.join("user.bazelrc")).expect("user.bazelrc");
            let line = rc
                .lines()
                .find(|line| line.contains("--test_env=PATH="))
                .expect("a test PATH line")
                .to_owned();
            seen.push(line);
            let env = fs::read_to_string(work.join("github_env")).expect("github_env");
            assert_eq!(env, "BAZEL_SH=C:/Program Files/Git/usr/bin/bash.exe\n");
        }
        assert_eq!(seen.len(), 2usize);
        assert_eq!(seen[0], seen[1], "the PATH followed the host");
        assert!(
            seen[0].contains(r"C:\\Program Files\\Git\\cmd"),
            "git.exe must stay reachable: {}",
            seen[0]
        );
    }
}
