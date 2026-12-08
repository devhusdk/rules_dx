//! Starlark harness exit test.
use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, PoisonError};

static SPAWN_LOCK: Mutex<()> = Mutex::new(());

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

/// A fork during the copy inherits the write fd and exec of `exe` fails with ETXTBSY.
fn spawn_copy(exe: &Path, cmd: &mut Command) -> Result<Child, String> {
    let _guard = SPAWN_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let _unused = fs::copy(dx_testing::env_file("STARLARK_HARNESS_BIN"), exe)
        .map_err(|err| format!("cannot copy the harness to {}: {err}", exe.display()))?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot run {}: {err}", exe.display()))
}

fn run_case(name: &str, expected: &str, actual: &str) -> Result<Output, String> {
    let scratch = dx_test_scratch::scratch(&format!("starlark-harness-exit-{name}"))?;
    let dir = scratch.path();
    let exe = dir.join(format!("probe_test{EXE_SUFFIX}"));
    let manifest = serde_json::json!({
        "version": 2i32,
        "name": "//pkg:probe",
        "checks": [
            {"kind": "equal", "name": name, "expected": expected, "actual": actual},
        ],
        "files": [],
        "observations": [],
    });
    write(
        &dir.join("probe_test.runfiles/_main/pkg/case.starlark_manifest.json"),
        manifest.to_string().as_bytes(),
    )?;
    let mut cmd = Command::new(&exe);
    let _unused = cmd
        .env(
            "STARLARK_HARNESS_MANIFEST",
            "_main/pkg/case.starlark_manifest.json",
        )
        .current_dir(dir);
    let child = spawn_copy(&exe, &mut cmd)?;
    child
        .wait_with_output()
        .map_err(|err| format!("cannot wait for {}: {err}", exe.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_check_exits_one_and_prints_the_fail_line() {
        let output = run_case("off", "3", "2").expect("run case");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(1i32),
            "stdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(stdout.contains("FAIL: off"), "{stdout}");
        assert!(
            stdout.contains("starlark_test: 0 passed, 1 failed"),
            "{stdout}"
        );
    }

    #[test]
    fn passing_checks_exit_zero() {
        let output = run_case("sum", "3", "3").expect("run case");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(0i32),
            "stdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(stdout.contains("PASS: sum"), "{stdout}");
        assert!(
            stdout.contains("starlark_test: 1 passed, 0 failed"),
            "{stdout}"
        );
    }

    #[test]
    fn a_missing_manifest_env_exits_one() {
        let scratch = dx_test_scratch::scratch("starlark-harness-exit-noenv").unwrap();
        let dir = scratch.path();
        let exe = dir.join(format!("probe_test{EXE_SUFFIX}"));
        let mut cmd = Command::new(&exe);
        let _unused = cmd.env_remove("STARLARK_HARNESS_MANIFEST").current_dir(dir);
        let child = spawn_copy(&exe, &mut cmd).expect("spawn copy");
        let output = child
            .wait_with_output()
            .unwrap_or_else(|err| panic!("cannot wait for {}: {err}", exe.display()));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1i32), "{stderr}");
        assert_eq!(output.stdout, Vec::<u8>::new());
        assert!(
            stderr.starts_with("starlark_harness: missing environment"),
            "{stderr}"
        );
    }
}
