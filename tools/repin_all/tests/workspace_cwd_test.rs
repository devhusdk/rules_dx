//! Checks the `repin_all` wrapper runs dx from the workspace.

#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use dx_test_scratch::scratch;
    use dx_testing::env_file;
    use std::fs;
    #[cfg(unix)]
    use std::fs::Permissions;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const FAKE_EXIT: i32 = 7;

    #[cfg(unix)]
    const DX_KEY: &str = "_main/cli/cli/dx";
    #[cfg(windows)]
    const DX_KEY: &str = "_main/cli/cli/dx.cmd";

    struct Setup {
        log: PathBuf,
        runfiles: PathBuf,
        workspace: PathBuf,
    }

    #[cfg(unix)]
    fn install_fake_dx(path: &Path) {
        use std::os::unix::fs::PermissionsExt as _;
        fs::write(
            path,
            format!(
                "#!/bin/sh\n{{ pwd; echo \"$*\"; echo \"${{RUNFILES_DIR:-unset}}|${{RUNFILES_MANIFEST_FILE:-unset}}|${{BUILD_WORKING_DIRECTORY:-unset}}\"; }} > \"$FAKE_DX_LOG\"\nexit {FAKE_EXIT}\n"
            ),
        )
        .expect("fake dx");
        fs::set_permissions(path, Permissions::from_mode(0o755)).expect("chmod");
    }

    #[cfg(windows)]
    fn install_fake_dx(path: &Path) {
        fs::write(
            path,
            "@echo off\r\nfor %%V in (RUNFILES_DIR RUNFILES_MANIFEST_FILE BUILD_WORKING_DIRECTORY) do if not defined %%V set \"%%V=unset\"\r\n> \"%FAKE_DX_LOG%\" echo %CD%\r\n>> \"%FAKE_DX_LOG%\" echo %*\r\n>> \"%FAKE_DX_LOG%\" echo %RUNFILES_DIR%^|%RUNFILES_MANIFEST_FILE%^|%BUILD_WORKING_DIRECTORY%\r\nexit /b 7\r\n",
        )
        .expect("fake dx");
    }

    fn setup(scratch: &Path) -> Setup {
        let runfiles = scratch.join("runfiles");
        let dx = runfiles.join(DX_KEY);
        fs::create_dir_all(dx.parent().expect("parent")).expect("runfiles tree");
        install_fake_dx(&dx);
        let workspace = scratch.join("checkout");
        fs::create_dir_all(&workspace).expect("workspace");
        Setup {
            log: scratch.join("dx.log"),
            runfiles,
            workspace,
        }
    }

    fn wrapper(setup: &Setup, args: &[&str]) -> Command {
        let mut command = Command::new(env_file("DX_REPIN_ALL"));
        let _configured: &mut Command = command
            .args(args)
            .current_dir(&setup.runfiles)
            .env("RUNFILES_DIR", &setup.runfiles)
            .env("JAVA_RUNFILES", &setup.runfiles)
            .env_remove("RUNFILES_MANIFEST_FILE")
            .env("DX_REPIN_DX", DX_KEY)
            .env("FAKE_DX_LOG", &setup.log)
            .env("BUILD_WORKSPACE_DIRECTORY", &setup.workspace)
            .env("BUILD_WORKING_DIRECTORY", &setup.workspace)
            .env_remove("BUILD_EXECROOT");
        command
    }

    fn recorded(setup: &Setup) -> Vec<String> {
        fs::read_to_string(&setup.log)
            .expect("fake dx ran")
            .lines()
            .map(|line| line.trim_end().to_owned())
            .collect()
    }

    // Rust quotes batch-file arguments that hold `=`, and `echo %*` keeps the quotes.
    fn recorded_args(setup: &Setup) -> String {
        recorded(setup)[1].replace('"', "")
    }

    fn assert_code(output: &Output, code: i32) {
        assert_eq!(output.status.code(), Some(code), "{output:?}");
    }

    #[test]
    fn dx_runs_in_the_workspace_with_the_outer_output_base() {
        let scratch_tmp = scratch("repin-cwd").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let setup = setup(&scratch);
        let output_base = scratch.join("ob");
        let execroot = output_base.join("execroot").join("_main");
        let output = wrapper(&setup, &["--extra"])
            .env("BUILD_EXECROOT", &execroot)
            .output()
            .expect("repin_all runs");
        assert_code(&output, FAKE_EXIT);
        let lines = recorded(&setup);
        assert_eq!(
            PathBuf::from(&lines[0]).canonicalize().expect("cwd"),
            setup.workspace.canonicalize().expect("workspace")
        );
        assert_eq!(
            recorded_args(&setup),
            format!(
                "update --bazel-startup-option=--output_base={} --extra",
                output_base.display()
            )
        );
        assert!(
            lines[2].starts_with("unset|unset|"),
            "runfiles env must not leak: {}",
            lines[2]
        );
        assert!(
            !lines[2].ends_with("|unset"),
            "BUILD_WORKING_DIRECTORY kept"
        );
    }

    #[test]
    fn no_execroot_adds_no_startup_option() {
        let scratch_tmp = scratch("repin-noexec").unwrap();
        let setup = setup(scratch_tmp.path());
        let output = wrapper(&setup, &["--extra"]).output().expect("runs");
        assert_code(&output, FAKE_EXIT);
        assert_eq!(recorded_args(&setup), "update --extra");
    }

    #[test]
    fn user_output_base_is_not_overridden() {
        let scratch_tmp = scratch("repin-user-ob").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let setup = setup(&scratch);
        let execroot = scratch.join("ob").join("execroot").join("_main");
        let output = wrapper(&setup, &["--bazel-startup-option=--output_base=/u"])
            .env("BUILD_EXECROOT", &execroot)
            .output()
            .expect("runs");
        assert_code(&output, FAKE_EXIT);
        assert_eq!(
            recorded_args(&setup),
            "update --bazel-startup-option=--output_base=/u"
        );
    }

    #[test]
    fn unset_build_workspace_directory_fails_without_running_dx() {
        let scratch_tmp = scratch("repin-unset").unwrap();
        let setup = setup(scratch_tmp.path());
        let output = wrapper(&setup, &[])
            .env_remove("BUILD_WORKSPACE_DIRECTORY")
            .output()
            .expect("runs");
        assert_code(&output, 2);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("BUILD_WORKSPACE_DIRECTORY is unset"),
            "stderr: {stderr}"
        );
        assert!(!setup.log.exists(), "dx must not run");
    }

    #[test]
    fn unresolved_dx_fails_without_running_it() {
        let scratch_tmp = scratch("repin-nodx").unwrap();
        let setup = setup(scratch_tmp.path());
        for value in [None, Some("_main/missing/dx")] {
            let mut command = wrapper(&setup, &[]);
            let _configured: &mut Command = match value {
                Some(key) => command.env("DX_REPIN_DX", key),
                None => command.env_remove("DX_REPIN_DX"),
            };
            let output = command.output().expect("runs");
            assert_code(&output, 2);
            assert!(!setup.log.exists(), "dx must not run");
        }
    }
}
