use super::{scratch_dir, write_artifact};
use crate::{
    CosignPin, OpRecord, OpState, SIGNING_ISSUER_DEFAULT, SigningError, cosign_git_version,
    signing_run, signing_sign_argv, signing_sign_assets, signing_verify_argv, signing_version_ok,
};
use core::error::Error;
use dx_path::host::host_filename;
use std::path::Path;
use std::path::PathBuf;

const IDENTITY: &str =
    "https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v0.0.0-dryrun";

#[test]
fn signing_argv_pins_bundle_and_version() {
    let sign = signing_sign_argv("/pin/cosign", "/tmp/a.bin", "a.bin.bundle");
    let verify = signing_verify_argv(
        "/pin/cosign",
        "/tmp/a.bin",
        "a.bin.bundle",
        "IDENT",
        "ISSUER",
    );
    assert_eq!(
        sign,
        [
            "/pin/cosign",
            "sign-blob",
            "--yes",
            "--bundle",
            "a.bin.bundle",
            "/tmp/a.bin"
        ]
    );
    assert_eq!(
        verify,
        [
            "/pin/cosign",
            "verify-blob",
            "--bundle",
            "a.bin.bundle",
            "--certificate-identity",
            "IDENT",
            "--certificate-oidc-issuer",
            "ISSUER",
            "/tmp/a.bin",
        ]
    );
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
        IDENTITY,
        SIGNING_ISSUER_DEFAULT,
        assets,
        false,
        &CosignPin::new(&path, "v9.8.7", sha.unwrap_or(&actual)),
        outdir,
    )
}

fn stub_cosign(
    dir: &Path,
    version_line: &str,
    (sign_exit, verify_exit): (i32, i32),
    stderr: &str,
) -> PathBuf {
    let tool = dx_testing::sidecar_tool(dir, "", "", 0);
    dx_testing::sidecar_reply(&tool, "version", &format!("{version_line}\n"), "", 0);
    dx_testing::sidecar_reply(&tool, "sign-blob", "", stderr, sign_exit);
    dx_testing::sidecar_reply(&tool, "verify-blob", "", stderr, verify_exit);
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
        IDENTITY,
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
    let scenario =
        |name: &str, version: &str, exits: (i32, i32), stderr: &str, sha: Option<&str>| {
            let tool = stub_cosign(&scratch.path().join(name), version, exits, stderr);
            stub_signing_scenario(&assets, &outdir, &tool, sha)
        };
    let rejected = [
        scenario("wrong-sha", good, (0, 0), "", Some(&"0".repeat(64))),
        scenario("longer-version", "GitVersion:    v9.8.70", (0, 0), "", None),
        scenario(
            "version-elsewhere",
            "cosign version v9.8.7 (go1.25)",
            (0, 0),
            "",
            None,
        ),
        scenario("sign-fails", good, (1, 0), "", None),
        scenario(
            "verify-fails",
            good,
            (0, 1),
            "error: none of the expected identities matched\n",
            None,
        ),
    ]
    .map(|run| {
        let err = run.expect_err("rejected");
        let kind = match err {
            SigningError::Pin(_) => "pin",
            SigningError::Sign(_) => "sign",
            _ => "other",
        };
        (kind, err.to_string())
    });
    let tool = |name: &str| scratch.path().join(name).join(host_filename("sidecar"));
    let stub_sha = dx_digest::sha256_file_hex(&tool("wrong-sha")).expect("hash stub");
    let (shown, bundle) = (&assets[0], outdir.join("artifact.bin.bundle"));
    let bundle = bundle.display();
    let pinned = "(pinned per deploy/private/release/pins.json)";
    assert_eq!(
        rejected,
        [
            (
                "pin",
                format!(
                    "signing: cosign at {} has sha256 {stub_sha}, want {} {pinned}; refusing to sign",
                    tool("wrong-sha").display(),
                    "0".repeat(64)
                )
            ),
            (
                "pin",
                format!("signing: cosign GitVersion must be v9.8.7 {pinned}; got: v9.8.70")
            ),
            (
                "pin",
                format!("signing: cosign GitVersion must be v9.8.7 {pinned}; got: none")
            ),
            (
                "sign",
                format!(
                    "signing: '{} sign-blob --yes --bundle {bundle} {shown}' failed for {shown}: \
                     exit status: 1; publishing nothing",
                    tool("sign-fails").display()
                )
            ),
            (
                "sign",
                format!(
                    "signing: '{} verify-blob --bundle {bundle} --certificate-identity {IDENTITY} \
                     --certificate-oidc-issuer {SIGNING_ISSUER_DEFAULT} {shown}' failed for {shown}: \
                     error: none of the expected identities matched; bundle rejected, publishing nothing",
                    tool("verify-fails").display()
                )
            ),
        ]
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
    assert_eq!(
        ok,
        format!(
            "signing: live sign with cosign v9.8.7 on https://tuf-repo-cdn.sigstore.dev:\n  \
             signed: {} -> {} (verified)\n",
            assets[0],
            bundle.display()
        )
    );
    let spawn_failed = [
        scenario(
            "gone-at-sign",
            &format!("#!/bin/sh\necho \"{good}\"\n/bin/rm -f \"$0\"\nexit 0\n"),
            None,
        ),
        scenario(
            "gone-at-verify",
            &fake_cosign(good, "/bin/rm -f \"$0\"; exit 0", "exit 0"),
            None,
        ),
    ]
    .map(|run| {
        let err = run.expect_err("spawn fails");
        (matches!(err, SigningError::Sign(_)), err.to_string())
    });
    let (shown, bundle) = (&assets[0], bundle.display());
    let gone = std::fs::metadata(scratch.path().join("gone-at-sign/cosign")).unwrap_err();
    assert_eq!(
        spawn_failed,
        [
            (
                true,
                format!(
                    "signing: cannot run cosign sign-blob --yes --bundle {bundle} {shown}: {gone}"
                )
            ),
            (
                true,
                format!(
                    "signing: cannot run cosign verify-blob --bundle {bundle} --certificate-identity {IDENTITY} \
                     --certificate-oidc-issuer {SIGNING_ISSUER_DEFAULT} {shown}: {gone}"
                )
            ),
        ]
    );
    scratch.close().expect("cleanup");
}

#[test]
fn signing_outdir_error_keeps_source() {
    let scratch = scratch_dir();
    let asset = write_artifact(scratch.path(), "artifact.bin", b"artifact bytes\n");
    let assets = [asset.to_string_lossy().into_owned()];
    let script = stub_cosign(
        &scratch.path().join("bin"),
        "GitVersion:    v9.8.7",
        (0, 0),
        "",
    );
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
    assert_eq!(
        err.to_string(),
        format!(
            "signing: cannot create {}: {}",
            blocker.join("out").display(),
            std::fs::create_dir_all(blocker.join("out")).unwrap_err()
        )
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
        let script = stub_cosign(&scratch.path().join(name), good, (0, 0), "");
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
    let (out, second_shown) = (scratch.path().join("out"), &assets[1]);
    assert_eq!(
        partial[1].detail,
        format!(
            "signing: '{} verify-blob --bundle {} --certificate-identity ID --certificate-oidc-issuer ISS {second_shown}' \
             failed for {second_shown}: exit status: 1; bundle rejected, publishing nothing",
            scratch
                .path()
                .join("bad-second")
                .join(host_filename("sidecar"))
                .display(),
            out.join("second.bin.bundle").display()
        )
    );
    scratch.close().expect("cleanup");
}
