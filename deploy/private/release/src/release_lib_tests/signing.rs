use super::{scratch_dir, write_artifact};
use crate::{
    CosignPin, OpRecord, OpState, SIGNING_ISSUER_DEFAULT, SigningError, cosign_git_version,
    signing_run, signing_sign_argv, signing_sign_assets, signing_verify_argv, signing_version_ok,
};
use core::error::Error;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn signing_argv_pins_bundle_and_version() {
    fn after<'argv>(argv: &'argv [String], flag: &str) -> Option<&'argv str> {
        let at = argv.iter().position(|arg| arg == flag)?;
        argv.get(at + 1).map(String::as_str)
    }
    let sign = signing_sign_argv("/pin/cosign", "/tmp/a.bin", "a.bin.bundle");
    assert_eq!(sign.first().map(String::as_str), Some("/pin/cosign"));
    assert!(sign.contains(&"sign-blob".to_owned()));
    assert_eq!(after(&sign, "--bundle"), Some("a.bin.bundle"));
    assert!(sign.contains(&"/tmp/a.bin".to_owned()));
    let verify = signing_verify_argv(
        "/pin/cosign",
        "/tmp/a.bin",
        "a.bin.bundle",
        "IDENT",
        "ISSUER",
    );
    assert_eq!(verify.first().map(String::as_str), Some("/pin/cosign"));
    assert!(verify.contains(&"verify-blob".to_owned()));
    assert_eq!(after(&verify, "--bundle"), Some("a.bin.bundle"));
    assert_eq!(after(&verify, "--certificate-identity"), Some("IDENT"));
    assert_eq!(after(&verify, "--certificate-oidc-issuer"), Some("ISSUER"));
    assert!(verify.contains(&"/tmp/a.bin".to_owned()));
    let real =
        "  ______   ______\nGitVersion:    v9.8.7\nGitCommit:     abc\nGoVersion:     go1.25\n";
    assert_eq!(cosign_git_version(real), Some("v9.8.7"));
    assert!(signing_version_ok(real, "v9.8.7"));
    assert!(!signing_version_ok("GitVersion:    v9.8.70\n", "v9.8.7"));
    assert!(!signing_version_ok("GitVersion:    v9.8.6\n", "v9.8.7"));
    assert!(!signing_version_ok(
        "cosign version v9.8.7 (go1.25)\n",
        "v9.8.7"
    ));
    assert!(!signing_version_ok(
        "GitCommit: v9.8.7\nGitVersion: v9.8.8\n",
        "v9.8.7"
    ));
    assert!(!signing_version_ok("", "v9.8.7"));
}

#[cfg(unix)]
fn write_fake_cosign(dir: &Path, body: &str) -> PathBuf {
    let script = dir.join("cosign");
    dx_testing::executable_script(&script, body);
    script
}

#[cfg(unix)]
fn fake_cosign(version_line: &str, sign: &str, verify: &str) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  version) echo \"{version_line}\"; exit 0;;\n  sign-blob) {sign};;\n  verify-blob) {verify};;\nesac\nexit 0\n"
    )
}

#[cfg(unix)]
fn signing_scenario(
    scratch: &Path,
    assets: &[String],
    outdir: &Path,
    name: &str,
    body: &str,
    sha: Option<&str>,
) -> Result<String, SigningError> {
    let script = write_fake_cosign(&scratch.join(name), body);
    let actual = dx_digest::sha256_file_hex(&script)
        .map_err(|error| SigningError::Sign(format!("hash fake cosign: {error}")))?;
    let path = script.to_string_lossy().into_owned();
    signing_run(
        "https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v0.0.0-dryrun",
        SIGNING_ISSUER_DEFAULT,
        assets,
        false,
        &CosignPin::new(&path, "v9.8.7", sha.unwrap_or(&actual)),
        outdir,
    )
}

fn stub_cosign(dir: &Path, version_line: &str, sign_exit: i32, verify_exit: i32) -> PathBuf {
    let tool = dx_testing::sidecar_tool(dir, "", "", 0);
    dx_testing::sidecar_reply(&tool, "version", &format!("{version_line}\n"), "", 0);
    dx_testing::sidecar_reply(&tool, "sign-blob", "", "", sign_exit);
    dx_testing::sidecar_reply(&tool, "verify-blob", "", "", verify_exit);
    tool
}

fn stub_signing_scenario(
    assets: &[String],
    outdir: &Path,
    tool: &Path,
    sha: Option<&str>,
) -> Result<String, SigningError> {
    let actual = dx_digest::sha256_file_hex(tool)
        .map_err(|error| SigningError::Sign(format!("hash fake cosign: {error}")))?;
    let path = tool.to_string_lossy().into_owned();
    signing_run(
        "https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v0.0.0-dryrun",
        SIGNING_ISSUER_DEFAULT,
        assets,
        false,
        &CosignPin::new(&path, "v9.8.7", sha.unwrap_or(&actual)),
        outdir,
    )
}

#[test]
fn signing_live_enforces_pinned_cosign() {
    let scratch = scratch_dir();
    let asset = write_artifact(scratch.path(), "artifact.bin", b"artifact bytes\n");
    let assets = [asset.to_string_lossy().into_owned()];
    let good = "GitVersion:    v9.8.7";
    let outdir = scratch.path().join("out");
    let scenario = |name: &str, version: &str, sign: i32, verify: i32, sha: Option<&str>| {
        let tool = stub_cosign(&scratch.path().join(name), version, sign, verify);
        stub_signing_scenario(&assets, &outdir, &tool, sha)
    };
    let err = scenario("wrong-sha", good, 0, 0, Some(&"0".repeat(64))).expect_err("wrong sha");
    assert!(matches!(err, SigningError::Pin(_)), "got {err:?}");
    assert!(err.to_string().contains("has sha256"), "got {err}");
    assert!(err.to_string().contains("refusing to sign"), "got {err}");
    let err_second =
        scenario("longer-version", "GitVersion:    v9.8.70", 0, 0, None).expect_err("v9.8.70");
    assert!(
        matches!(err_second, SigningError::Pin(_)),
        "got {err_second:?}"
    );
    assert!(
        err_second.to_string().contains("GitVersion must be v9.8.7"),
        "got {err_second}"
    );
    assert!(
        err_second.to_string().contains("got: v9.8.70"),
        "got {err_second}"
    );
    let err_third = scenario(
        "version-elsewhere",
        "cosign version v9.8.7 (go1.25)",
        0,
        0,
        None,
    )
    .expect_err("no GitVersion line");
    assert!(
        matches!(err_third, SigningError::Pin(_)),
        "got {err_third:?}"
    );
    assert!(
        err_third.to_string().contains("got: none"),
        "got {err_third}"
    );
    let err_fourth = scenario("sign-fails", good, 1, 0, None).expect_err("sign fails");
    assert!(
        matches!(err_fourth, SigningError::Sign(_)),
        "got {err_fourth:?}"
    );
    assert!(
        err_fourth.to_string().contains("failed for"),
        "got {err_fourth}"
    );
    assert!(
        err_fourth.to_string().contains("publishing nothing"),
        "got {err_fourth}"
    );
    let err_fifth = scenario("verify-fails", good, 0, 1, None).expect_err("verify fails");
    assert!(
        matches!(err_fifth, SigningError::Sign(_)),
        "got {err_fifth:?}"
    );
    assert!(
        err_fifth.to_string().contains("bundle rejected"),
        "got {err_fifth}"
    );
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
#[test]
fn signing_live_signs_and_reports_spawn_failures() {
    let scratch = scratch_dir();
    let asset = write_artifact(scratch.path(), "artifact.bin", b"artifact bytes\n");
    let assets = [asset.to_string_lossy().into_owned()];
    let good = "GitVersion:    v9.8.7";
    let outdir = scratch.path().join("out");
    let scenario = |name: &str, body: &str, sha: Option<&str>| {
        signing_scenario(scratch.path(), &assets, &outdir, name, body, sha)
    };
    let bundle = outdir.join("artifact.bin.bundle");
    let ok = scenario(
        "all-ok",
        &fake_cosign(good, "touch \"$4\"; exit 0", "test -f \"$3\""),
        None,
    )
    .expect("live sign");
    assert!(bundle.is_file(), "missing {}", bundle.display());
    assert!(ok.contains("live sign with cosign v9.8.7"), "got {ok}");
    assert!(
        ok.contains(&format!("signed: {} -> {}", assets[0], bundle.display())),
        "got {ok}"
    );
    assert!(ok.contains("(verified)"), "got {ok}");
    let err_sixth = scenario(
        "gone-at-sign",
        &format!("#!/bin/sh\necho \"{good}\"\n/bin/rm -f \"$0\"\nexit 0\n"),
        None,
    )
    .expect_err("sign spawn fails");
    assert!(
        matches!(err_sixth, SigningError::Sign(_)),
        "got {err_sixth:?}"
    );
    assert!(
        err_sixth.to_string().contains("cosign sign-blob"),
        "got {err_sixth}"
    );
    assert!(
        err_sixth.to_string().starts_with("signing: cannot run '"),
        "got {err_sixth}"
    );
    let err_seventh = scenario(
        "gone-at-verify",
        &fake_cosign(good, "/bin/rm -f \"$0\"; exit 0", "exit 0"),
        None,
    )
    .expect_err("verify spawn fails");
    assert!(
        matches!(err_seventh, SigningError::Sign(_)),
        "got {err_seventh:?}"
    );
    assert!(
        err_seventh.to_string().contains("cannot run '"),
        "got {err_seventh}"
    );
    assert!(
        err_seventh.to_string().contains("cosign verify-blob"),
        "got {err_seventh}"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn signing_outdir_error_keeps_source() {
    let scratch = scratch_dir();
    let asset = write_artifact(scratch.path(), "artifact.bin", b"artifact bytes\n");
    let assets = [asset.to_string_lossy().into_owned()];
    let script = stub_cosign(&scratch.path().join("bin"), "GitVersion:    v9.8.7", 0, 0);
    let sha256 = dx_digest::sha256_file_hex(&script).expect("hash fake cosign");
    let path = script.to_string_lossy().into_owned();
    let blocker = write_artifact(scratch.path(), "blocker", b"file\n");
    let err = signing_run(
        "ID",
        "ISS",
        &assets,
        false,
        &CosignPin::new(&path, "v9.8.7", &sha256),
        &blocker.join("out"),
    )
    .expect_err("outdir under a file");
    assert!(matches!(err, SigningError::Outdir(_)), "got {err:?}");
    assert!(
        err.to_string().starts_with("signing: cannot create "),
        "got {err}"
    );
    assert!(Error::source(&err).is_some());
    scratch.close().expect("cleanup");
}

#[test]
fn signing_records_track_failure_and_partial() {
    let scratch = scratch_dir();
    let first = write_artifact(scratch.path(), "first.bin", b"one\n");
    let second = write_artifact(scratch.path(), "second.bin", b"two\n");
    let assets = [
        first.to_string_lossy().into_owned(),
        second.to_string_lossy().into_owned(),
    ];
    let good = "GitVersion:    v9.8.7";
    let run = |name: &str, verify: &[(&str, i32)]| -> Vec<OpRecord> {
        let script = stub_cosign(&scratch.path().join(name), good, 0, 0);
        for &(key, exit) in verify {
            dx_testing::sidecar_reply(&script, key, "", "", exit);
        }
        let path = script.to_string_lossy().into_owned();
        let pin = CosignPin::new(&path, "v9.8.7", "");
        signing_sign_assets("ID", "ISS", &assets, &pin, &scratch.path().join("out"))
    };
    let states = |records: &[OpRecord]| {
        records
            .iter()
            .map(|record| record.state)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        states(&run("ok", &[])),
        [OpState::Executed, OpState::Executed]
    );
    assert_eq!(
        states(&run("bad-first", &[("verify-blob", 1)])),
        [OpState::Failed]
    );
    let partial = run("bad-second", &[("verify-blob.1", 1)]);
    assert_eq!(states(&partial), [OpState::Executed, OpState::Partial]);
    assert!(
        partial[1].detail.contains("bundle rejected"),
        "got {}",
        partial[1].detail
    );
    scratch.close().expect("cleanup");
}
