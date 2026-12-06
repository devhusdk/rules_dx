#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! The setup-bazel scripts build dx without a second analysis and wait only for the Xcode deletes.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::path::Path;
    use std::process::{Command, Output};

    fn executable(path: &Path, text: &str) {
        dx_testing::write(path, text);
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("make it executable");
    }

    fn run(script: &str, args: &[&str], work: &Path, vars: &[(&str, &str)]) -> Output {
        Command::new("bash")
            .arg(dx_testing::env_file(script))
            .args(args)
            .current_dir(work)
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", work.join("bin").display()),
            )
            .env("RUNNER_TEMP", work.join("temp"))
            .env("GITHUB_PATH", work.join("github_path"))
            .env("GITHUB_ENV", work.join("github_env"))
            .envs(vars.iter().copied())
            .output()
            .expect("run script")
    }

    #[test]
    fn dx_is_built_and_located_without_analyzing_again() {
        let scratch = dx_test_scratch::scratch("build_dx").unwrap();
        let work = scratch.path();
        let out = work.join("out");
        fs::create_dir_all(out.join("cli/cli")).expect("out dir");
        fs::write(out.join("cli/cli/dx"), "dx binary").expect("dx");
        let fake = format!(
            "#!/bin/sh\necho \"$*\" >> '{log}'\ncase \"$1\" in\n  info) echo '{out}' ;;\nesac\n",
            log = work.join("calls").display(),
            out = out.display()
        );
        executable(&work.join("bazel_fake"), &fake);
        let done = run(
            "DX_BUILD_DX_SH",
            &[],
            work,
            &[
                ("BAZEL_BIN", work.join("bazel_fake").to_str().unwrap()),
                ("BAZEL_CONFIG", "--config=ci"),
                ("BB_ARGS", "--remote_cache=x"),
            ],
        );
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let calls = dx_testing::read(&work.join("calls"));
        let verbs: Vec<&str> = calls
            .lines()
            .filter_map(|line| line.split(' ').next())
            .collect();
        assert_eq!(verbs, ["build", "info"], "{calls}");
        let build_flags = calls.lines().next().unwrap().trim_start_matches("build ");
        let info_flags = calls
            .lines()
            .nth(1)
            .unwrap()
            .trim_start_matches("info ")
            .trim_end_matches(" bazel-bin");
        assert!(
            build_flags.starts_with(info_flags),
            "{build_flags} vs {info_flags}"
        );
        assert_eq!(dx_testing::read(&work.join("temp/dx-path/dx")), "dx binary");
        assert_eq!(
            dx_testing::read(&work.join("github_path")).trim_end(),
            work.join("temp/dx-path").to_str().unwrap()
        );
    }

    #[test]
    fn the_wait_ends_after_the_xcode_deletes_but_not_the_android_one() {
        let scratch = dx_test_scratch::scratch("free_macos").unwrap();
        let work = scratch.path();
        let apps = work.join("Applications");
        for name in ["Xcode_16.app", "Xcode_15.app", "Keep.app"] {
            fs::create_dir_all(apps.join(name).join("Contents/Developer")).expect("app");
        }
        symlink(apps.join("Xcode_16.app"), apps.join("Xcode.app")).expect("link");
        let android = work.join("android");
        fs::create_dir_all(&android).expect("android");
        executable(
            &work.join("bin/xcode-select"),
            &format!(
                "#!/bin/sh\necho '{}'\n",
                apps.join("Xcode_16.app/Contents/Developer").display()
            ),
        );
        executable(&work.join("bin/sudo"), "#!/bin/sh\nexec \"$@\"\n");
        executable(&work.join("bin/df"), "#!/bin/sh\n");
        fs::create_dir_all(work.join("temp")).expect("temp");
        let vars = [
            ("DX_APPLICATIONS", apps.to_str().unwrap()),
            ("ANDROID_HOME", android.to_str().unwrap()),
        ];
        let started = run("DX_FREE_MACOS_SH", &["start"], work, &vars);
        assert!(
            started.status.success(),
            "{}",
            String::from_utf8_lossy(&started.stderr)
        );
        let waited = run("DX_FREE_MACOS_SH", &["wait-xcode"], work, &vars);
        assert!(
            waited.status.success(),
            "{}",
            String::from_utf8_lossy(&waited.stderr)
        );
        assert!(apps.join("Xcode_16.app").exists());
        assert!(!apps.join("Xcode_15.app").exists());
        assert!(apps.join("Keep.app").exists());
        let env = dx_testing::read(&work.join("github_env"));
        assert!(env.contains("ANDROID_HOME=\n"), "{env}");
    }

    #[test]
    fn waiting_without_a_cleanup_returns_at_once() {
        let scratch = dx_test_scratch::scratch("free_macos_idle").unwrap();
        let done = run("DX_FREE_MACOS_SH", &["wait-xcode"], scratch.path(), &[]);
        assert!(done.status.success());
    }
}
