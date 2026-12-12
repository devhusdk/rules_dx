use super::nested_crate;
use crate::Env;
use crate::crates::CratesError;
use crate::crates::cargo::{
    Cargo, cargo_failure_lines, cargo_publish, crates_package_check, crates_publish_staged,
};
use crate::crates::manifest_name;
use crate::crates::vendor::crates_package_paths;
use crate::test_support::{scratch_dir, stub_tool};
use std::path::Path;

#[test]
fn crates_publish_staged_failure_is_reported_for_caller_cleanup() {
    let scratch = scratch_dir();
    let staging = scratch.path().join("crates-publish-x");
    let missing = vec![scratch.path().join(format!("missing/{}", manifest_name()))];
    let error = crates_publish_staged(
        &Cargo {
            env: &Env::default(),
            program: Path::new("cargo"),
            toolchain: &[],
        },
        &missing,
        &staging,
        "crates_demo",
        "0.0.0",
        "t",
    )
    .expect_err("stage fails");
    assert!(matches!(error, CratesError::Stage(_)));
    assert!(
        error
            .to_string()
            .starts_with("crates_deploy: cannot stage ")
    );
}

#[test]
fn cargo_failure_lines_keep_last_lines_and_hide_token() {
    let stderr: String = (1i32..=50i32).fold(String::new(), |mut text, n| {
        text.push_str("line ");
        text.push_str(&n.to_string());
        text.push_str(" s3cret\n");
        text
    });
    let lines = cargo_failure_lines(stderr.as_bytes(), "s3cret");
    assert_eq!(lines.len(), 40);
    assert_eq!(lines[0], "line 11 [redacted]");
    assert_eq!(lines[39], "line 50 [redacted]");
}

#[test]
fn cargo_publish_shows_cargo_reason() {
    let scratch = scratch_dir();
    let fake = stub_tool(scratch.path(), "cargo-uploaded");
    let error = cargo_publish(
        &Cargo {
            env: &Env::default(),
            program: &fake,
            toolchain: &[],
        },
        &scratch.path().join(manifest_name()),
        "s3cret",
    )
    .expect_err("publish fails");
    assert!(matches!(
        error,
        CratesError::CargoFailed {
            command: "cargo publish",
            ..
        }
    ));
    assert!(!format!("{error:?}").contains("s3cret"));
    let message = error.to_string();
    assert!(
        message.contains("cargo publish failed with exit status: 101"),
        "{message}"
    );
    assert!(
        message.contains("\ncargo: error: crate version 0.0.0 is already uploaded"),
        "{message}"
    );
    assert!(message.contains("\ncargo: token [redacted]"), "{message}");
    assert!(!message.contains("s3cret"), "{message}");
}

#[test]
fn package_check_fails_with_cargo_message() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let mapped = crates_package_paths(&files).expect("paths");
    let fake = stub_tool(scratch.path(), "cargo-no-license");
    let error = crates_package_check(
        &Cargo {
            env: &Env::default(),
            program: &fake,
            toolchain: &[],
        },
        &mapped,
    )
    .expect_err("rejected");
    assert!(matches!(
        error,
        CratesError::CargoFailed {
            command: "cargo package --list",
            ..
        }
    ));
    let message = error.to_string();
    assert!(
        message.contains("cargo: error: no license or license-file"),
        "{message}"
    );
    let passing = stub_tool(scratch.path(), "succeed");
    crates_package_check(
        &Cargo {
            env: &Env::default(),
            program: &passing,
            toolchain: &[],
        },
        &mapped,
    )
    .expect("expected success");
}
