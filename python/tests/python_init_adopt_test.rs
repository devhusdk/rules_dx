#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::{read, write};
    use std::process::Command;

    #[test]
    fn init_adopts_an_existing_python_tree() {
        let scratch = dx_test_scratch::tempdir("python-service-adopt");
        let dir = scratch.path();
        write(
            &dir.join("pyproject.toml"),
            "[project]\nname = \"shop\"\nversion = \"0.1.0\"\n",
        );
        write(&dir.join("MODULE.bazel"), "module(name = \"shop\")\n");
        write(&dir.join("app/main.py"), "print(\"hi\")\n");
        let home = dx_test_scratch::tempdir("python-service-adopt-home");
        let invoke = |args: &[&str]| {
            let mut command = Command::new(dx_testing::dx_binary());
            let _configured = command.current_dir(dir).args(args);
            if args.contains(&"--apply") {
                let _accepted = command.args(dx_testing::cli::host_license_args());
            }
            dx_testing::hermetic_env(&mut command, home.path())
                .env("PATH", dx_test_git::path_with_git([]))
                .run_output()
                .unwrap_or_else(|error| panic!("run dx: {error}"))
        };
        let checked = invoke(&["init"]);
        assert_eq!(checked.status.code(), Some(1i32), "{checked:?}");
        assert!(String::from_utf8_lossy(&checked.stderr).contains("init drift"));
        assert!(!dir.join("REPO.bazel").exists());
        let applied = invoke(&["init", "--apply", "--no-generate"]);
        assert_eq!(applied.status.code(), Some(0i32), "{applied:?}");
        for file in ["REPO.bazel", ".github/workflows/ci.yml"] {
            assert!(dir.join(file).is_file(), "{file} missing");
        }
        assert_eq!(read(&dir.join("app/main.py")), "print(\"hi\")\n");
    }
}
