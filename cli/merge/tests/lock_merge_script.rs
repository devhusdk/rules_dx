//! The crate.
#![expect(
    clippy::disallowed_methods,
    reason = "the test runs the driver script as a child process"
)]

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path;
    use std::path::Path;
    use std::process::Command;
    use std::process::Output;

    const BASE: &str = "a\nb\nc\n";
    const OURS: &str = "a\nours\nc\n";
    const THEIRS: &str = "a\ntheirs\nc\n";

    #[test]
    fn a_built_dx_receives_the_merge_arguments_and_decides_the_exit() {
        for code in [0_i32, 1_i32] {
            let scratch = dx_test_scratch::scratch("lock-merge-built").unwrap();
            let bin = scratch.path().join("bazel-bin/cli/cli");
            fs::create_dir_all(&bin).unwrap();
            fs::write(
                bin.join("dx"),
                format!("#!/bin/sh\necho \"$@\" > args\nexit {code}\n"),
            )
            .unwrap();
            let chmod = Command::new("chmod")
                .arg("+x")
                .arg(bin.join("dx"))
                .status()
                .unwrap();
            assert!(chmod.success());
            let output = drive(scratch.path());
            assert_eq!(output.status.code(), Some(code));
            let args = fs::read_to_string(scratch.path().join("args")).unwrap();
            assert_eq!(args.trim(), "lock_merge base ours theirs MODULE.bazel.lock");
            let ours = fs::read_to_string(scratch.path().join("ours")).unwrap();
            assert_eq!(ours, OURS);
        }
    }

    fn drive(dir: &Path) -> Output {
        for (name, text) in [("base", BASE), ("ours", OURS), ("theirs", THEIRS)] {
            fs::write(dir.join(name), text).unwrap();
        }
        let script = path::absolute(env::var("DX_LOCK_MERGE").unwrap()).unwrap();
        Command::new("sh")
            .arg(script)
            .args(["base", "ours", "theirs", "MODULE.bazel.lock"])
            .current_dir(dir)
            .output()
            .unwrap()
    }

    #[test]
    fn without_a_built_dx_the_driver_takes_the_incoming_lock_and_succeeds() {
        let scratch = dx_test_scratch::scratch("lock-merge-fallback").unwrap();
        let output = drive(scratch.path());
        assert!(output.status.success());
        let ours = fs::read_to_string(scratch.path().join("ours")).unwrap();
        assert_eq!(ours, THEIRS);
    }
}
