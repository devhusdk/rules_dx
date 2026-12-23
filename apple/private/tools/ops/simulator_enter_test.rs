use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use dx_testing::CommandExt as _;

const INSERT: &str = if cfg!(target_os = "macos") {
    "DYLD_INSERT_LIBRARIES"
} else {
    "LD_PRELOAD"
};

fn probe(directory: &Path, args: &[&str]) -> Output {
    Command::new(dx_testing::process_probe())
        .args(args)
        .env(INSERT, dx_testing::env_file("DX_SIMULATOR_ENTER"))
        .env("DX_SIMULATOR_DIRECTORY", directory)
        .env("DX_SIMULATOR_PATH", ".:/usr/bin")
        .env("PATH", "/replaced")
        .run_output()
        .unwrap_or_else(|error| panic!("start the probe: {error}"))
}

#[test]
fn a_program_starts_in_the_directory_with_the_path() {
    let scratch = dx_test_scratch::tempdir("simulator_enter");
    let directory = fs::canonicalize(scratch.path()).expect("the scratch directory exists");
    let output = probe(
        &directory,
        &[
            "--print-cwd",
            "--require-env=PATH=.:/usr/bin",
            "--forbid-env=DYLD_INSERT_LIBRARIES",
            "--forbid-env=DX_SIMULATOR_DIRECTORY",
            "--forbid-env=DX_SIMULATOR_PATH",
            "--exit-code=7",
        ],
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}\n", directory.display()),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(7));
}

#[test]
fn a_missing_directory_is_named_and_the_program_never_runs() {
    let scratch = dx_test_scratch::tempdir("simulator_enter_missing");
    let missing = scratch.path().join("missing");
    let output = probe(&missing, &["--print-cwd"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains(&*missing.to_string_lossy()), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
}
