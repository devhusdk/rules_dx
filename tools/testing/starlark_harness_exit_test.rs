use std::fs;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

fn spawn_copy(exe: &Path, cmd: &mut Command) -> Result<Child, String> {
    let hold = dx_testing::holding();
    let _unused = fs::copy(dx_testing::env_file("STARLARK_HARNESS_BIN"), exe)
        .map_err(|err| format!("cannot copy the harness to {}: {err}", exe.display()))?;
    drop(hold);
    let _fork = dx_testing::forking();
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot run {}: {err}", exe.display()))
}

fn run_case(name: &str, expected: &str, actual: &str) -> Result<Output, String> {
    let scratch = dx_test_scratch::scratch(&format!("starlark-harness-exit-{name}"))?;
    let dir = scratch.path();
    let exe = dir.join(dx_path::host::host_filename("probe_test"));
    let manifest = serde_json::json!({
        "version": 2i32,
        "name": "//pkg:probe",
        "checks": [
            {"kind": "equal", "name": name, "expected": expected, "actual": actual},
        ],
        "files": [],
        "observations": [],
    });
    dx_testing::write(
        &dir.join("probe_test.runfiles/_main/pkg/case.starlark_manifest.json"),
        manifest.to_string(),
    );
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
    use dx_testing::exit_codes;

    #[test]
    fn the_exit_code_is_one_exactly_when_a_check_fails() {
        let cases = [
            (
                "off",
                "2",
                1i32,
                "FAIL: off\n  expected: 3\n  actual:   2\nstarlark_test: 0 passed, 1 failed\n",
            ),
            (
                "sum",
                "3",
                0i32,
                "PASS: sum\nstarlark_test: 1 passed, 0 failed\n",
            ),
        ];
        for (name, actual, code, stdout) in cases {
            let output = run_case(name, "3", actual).expect("run case");
            dx_testing::assert_exit_code(&output, code);
            assert_eq!(
                (exit_codes::stdout(&output), exit_codes::stderr(&output)),
                (stdout.to_owned(), String::new()),
                "{name}"
            );
        }
    }

    #[test]
    fn a_missing_manifest_env_exits_one() {
        let scratch = dx_test_scratch::tempdir("starlark-harness-exit-noenv");
        let dir = scratch.path();
        let exe = dir.join(dx_path::host::host_filename("probe_test"));
        let mut cmd = Command::new(&exe);
        let _unused = cmd.env_remove("STARLARK_HARNESS_MANIFEST").current_dir(dir);
        let child = spawn_copy(&exe, &mut cmd).expect("spawn copy");
        let output = child
            .wait_with_output()
            .unwrap_or_else(|err| panic!("cannot wait for {}: {err}", exe.display()));
        dx_testing::assert_exit_code(&output, 1);
        assert_eq!(
            (exit_codes::stdout(&output), exit_codes::stderr(&output)),
            (
                String::new(),
                "starlark_harness: missing environment STARLARK_HARNESS_MANIFEST: environment variable not found\n".to_owned()
            )
        );
    }
}
