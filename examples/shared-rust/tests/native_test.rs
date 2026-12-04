//! Runs the native board binary relocated away from its build tree.

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::{env, fs};

    const ASSETS: &str = "examples/shared-rust/assets";

    const EXPECTED: &str = "ok:added 5
ok:done 2
ok:attached notes.txt to 5
[x] 1 Pin the Rust toolchain
[x] 2 Draft release notes @notes.txt
[ ] 3 Record emulator evidence
[ ] 4 Ship the browser build
[ ] 5 Ship the native build @notes.txt
summary tasks=5 done=2 open=3 assets=2
asset notes.txt bytes=41 adler32:3d6a0e9d
";

    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn relocated() -> (dx_test_scratch::TempDir, PathBuf) {
        let rel = env::var("DX_TASKS").expect("DX_TASKS names the native binary");
        let scratch = dx_test_scratch::scratch("tasks-native").unwrap();
        let dir = scratch.path();
        let source = dx_testing::resolve_runfiles(&rel);
        let bin = dir.join(source.file_name().expect("binary file name"));
        let _copied = fs::copy(&source, &bin).expect("relocate the binary");
        for name in ["board.txt", "notes.txt"] {
            let asset = dx_testing::resolve_runfiles(&format!("{ASSETS}/{name}"));
            let _asset_copied = fs::copy(asset, dir.join(name)).expect("relocate the asset");
        }
        (scratch, bin)
    }

    fn run(bin: &Path, args: &[&str]) -> dx_testing::Run {
        dx_testing::run(bin, args, &[]).expect("run the native board")
    }

    #[test]
    fn relocated_binary_applies_commands_over_packaged_resources() {
        let _serial = serial();
        let (scratch, bin) = relocated();
        let dir = scratch.path();
        let board = dir.join("board.txt");
        let notes = format!("--asset={}", dir.join("notes.txt").display());
        let result = run(
            &bin,
            &[
                &notes,
                board.to_str().expect("utf8 path"),
                "add Ship the native build",
                "done 2",
                "attach 5 notes.txt",
            ],
        );
        assert!(result.status.success(), "stderr: {}", result.stderr);
        assert_eq!(result.stdout, EXPECTED);
        assert_eq!(result.stderr, "core:2.0.0 build=dev\n");
    }

    #[test]
    fn rejected_command_exits_one_with_its_kind() {
        let _serial = serial();
        let (scratch, bin) = relocated();
        let dir = scratch.path();
        let board = dir.join("board.txt");
        let result = run(&bin, &[board.to_str().expect("utf8 path"), "launch 1"]);
        assert_eq!(result.status.code(), Some(1_i32));
        assert_eq!(result.stdout, "");
        assert_eq!(
            result.stderr,
            "err:unknown_command: unknown command \"launch\"\n"
        );
    }

    #[test]
    fn malformed_or_missing_board_exits_two() {
        let _serial = serial();
        let (scratch, bin) = relocated();
        let dir = scratch.path();
        let broken = dir.join("broken.txt");
        fs::write(&broken, "[x] fine\noops\n").expect("write broken board");
        let broken_run = run(&bin, &[broken.to_str().expect("utf8 path")]);
        assert_eq!(broken_run.status.code(), Some(2_i32));
        assert_eq!(
            broken_run.stderr,
            "err:missing_marker: line 2 does not start with [ ] or [x]\n"
        );
        let missing = dir.join("missing.txt");
        let missing_run = run(&bin, &[missing.to_str().expect("utf8 path")]);
        assert_eq!(missing_run.status.code(), Some(2_i32));
        assert!(
            missing_run.stderr.starts_with("err:unreadable: "),
            "stderr: {}",
            missing_run.stderr
        );
        let usage_run = run(&bin, &[]);
        assert_eq!(usage_run.status.code(), Some(2_i32));
        assert!(usage_run.stderr.starts_with("usage: tasks"));
    }
}
