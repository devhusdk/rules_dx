//! Runs the optimized native and WASI releases relocated away from their build tree.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    const ASSETS: &str = "examples/shared-rust/assets";

    const EXPECTED: &str = "ok:added 5
[x] 1 Pin the Rust toolchain
[ ] 2 Draft release notes @notes.txt
[ ] 3 Record emulator evidence
[ ] 4 Ship the browser build
[ ] 5 Ship the release
summary tasks=5 done=1 open=4 assets=1
asset notes.txt bytes=41 adler32:3d6a0e9d
";

    static SERIAL: Mutex<()> = Mutex::new(());

    fn stage(prefix: &str, artifact: &Path, name: &str) -> (dx_test_scratch::TempDir, PathBuf) {
        let scratch = dx_test_scratch::scratch(prefix).unwrap();
        let dir = scratch.path();
        let target = dir.join(name);
        let _copied = fs::copy(artifact, &target).expect("relocate the artifact");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755_u32)).expect("chmod");
        for asset in ["board.txt", "notes.txt"] {
            let source = dx_testing::resolve_runfiles(&format!("{ASSETS}/{asset}"));
            let _asset_copied = fs::copy(source, dir.join(asset)).expect("relocate the asset");
        }
        (scratch, target)
    }

    fn serial() -> MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[test]
    fn optimized_native_release_runs_relocated() {
        let _serial = serial();
        let (scratch, bin) = stage(
            "tasks-release",
            &dx_testing::env_file("DX_TASKS_RELEASE"),
            "tasks",
        );
        let dir = scratch.path();
        let notes = format!("--asset={}", dir.join("notes.txt").display());
        let board = dir.join("board.txt");
        let result = dx_testing::run(
            &bin,
            &[
                &notes,
                board.to_str().expect("utf8 path"),
                "add Ship the release",
            ],
            &[],
        )
        .expect("run the release binary");
        assert!(result.status.success(), "stderr: {}", result.stderr);
        assert_eq!(result.stdout, EXPECTED);
        assert_eq!(result.stderr, "core:2.0.0 build=release\n");
    }

    #[test]
    fn optimized_wasi_release_runs_relocated_under_wasmtime() {
        let _serial = serial();
        let (scratch, module) = stage(
            "tasks-wasi-release",
            &dx_testing::env_file("DX_TASKS_WASI_RELEASE"),
            "tasks.wasm",
        );
        let bytes = fs::read(&module).expect("read the module");
        assert_eq!(&bytes[..4], b"\0asm", "release module is not Wasm");
        let preopen = format!("{}::/data", scratch.path().display());
        let result = dx_testing::run(
            &dx_testing::env_file("DX_WASMTIME"),
            &[
                "run",
                "--dir",
                &preopen,
                module.to_str().expect("utf8 path"),
                "--asset=/data/notes.txt",
                "/data/board.txt",
                "add Ship the release",
            ],
            &[],
        )
        .expect("run the release module");
        assert!(result.status.success(), "stderr: {}", result.stderr);
        assert_eq!(result.stdout, EXPECTED);
        assert_eq!(result.stderr, "core:2.0.0 build=release\n");
    }

    #[test]
    fn wasi_module_without_a_preopen_reports_unreadable() {
        let _serial = serial();
        let (_scratch, module) = stage(
            "tasks-wasi-capability",
            &dx_testing::env_file("DX_TASKS_WASI_RELEASE"),
            "tasks.wasm",
        );
        let result = dx_testing::run(
            &dx_testing::env_file("DX_WASMTIME"),
            &[
                "run",
                module.to_str().expect("utf8 path"),
                "/board/board.txt",
            ],
            &[],
        )
        .expect("run the module without a preopen");
        assert_eq!(result.status.code(), Some(2_i32));
        assert_eq!(result.stdout, "");
        assert!(
            result
                .stderr
                .starts_with("err:unreadable: /board/board.txt"),
            "stderr: {}",
            result.stderr
        );
    }
}
