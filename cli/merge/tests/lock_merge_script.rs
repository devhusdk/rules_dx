#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env::consts::EXE_SUFFIX;
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use std::process::Output;

    const BASE: &str = "a\nb\nc\n";
    const OURS: &str = "a\nours\nc\n";
    const THEIRS: &str = "a\ntheirs\nc\n";

    #[test]
    fn a_built_dx_receives_the_merge_arguments_and_decides_the_exit() {
        for code in [0i32, 1i32] {
            let scratch = dx_test_scratch::scratch("lock-merge-built").unwrap();
            let bin = scratch.path().join("bazel-bin/cli/cli");
            fs::create_dir_all(&bin).unwrap();
            dx_testing::copy_executable(
                &dx_testing::env_file("DX_STUB_DX"),
                &bin.join(format!("dx{EXE_SUFFIX}")),
            );
            let output = drive(scratch.path(), code);
            assert_eq!(output.status.code(), Some(code));
            let args = fs::read_to_string(scratch.path().join("args")).unwrap();
            assert_eq!(args.trim(), "lock_merge base ours theirs MODULE.bazel.lock");
            let ours = fs::read_to_string(scratch.path().join("ours")).unwrap();
            assert_eq!(ours, OURS);
        }
    }

    fn drive(dir: &Path, stub_exit: i32) -> Output {
        for (name, text) in [("base", BASE), ("ours", OURS), ("theirs", THEIRS)] {
            fs::write(dir.join(name), text).unwrap();
        }
        let script = dx_testing::env_file("DX_LOCK_MERGE");
        Command::new("sh")
            .arg(script.to_str().unwrap().replace('\\', "/"))
            .args(["base", "ours", "theirs", "MODULE.bazel.lock"])
            .current_dir(dir)
            .env("DX_STUB_EXIT", stub_exit.to_string())
            .run_output()
            .unwrap()
    }

    #[test]
    fn without_a_built_dx_the_driver_takes_the_incoming_lock_and_succeeds() {
        let scratch = dx_test_scratch::scratch("lock-merge-fallback").unwrap();
        let output = drive(scratch.path(), 0);
        assert!(output.status.success());
        let ours = fs::read_to_string(scratch.path().join("ours")).unwrap();
        assert_eq!(ours, THEIRS);
    }
}
