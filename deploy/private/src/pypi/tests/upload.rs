use super::{upload_fixture, wheel_bytes};
use crate::Env;
use crate::pypi::auth::{PypiAuth, pypi_auth, pypi_credentials, pypi_scrub};
use crate::pypi::upload::{PypiUpload, pypi_duplicate_note, pypi_upload};
use crate::pypi::{PYPI_GATE, pypi_main};
use crate::test_support::{assert_refuses_placeholder, fake_env, scratch_dir, stub_tool};
use dx_testing::{path_text, sidecar_named, sidecar_reply};
use std::fs;
use std::path::Path;

fn twine_calls(log: &Path) -> Vec<Vec<String>> {
    fs::read_to_string(log)
        .expect("argv")
        .lines()
        .map(|line| line.split(' ').map(str::to_owned).collect())
        .collect()
}

fn words<'a>(words: &'a [&str]) -> impl Iterator<Item = String> + 'a {
    words.iter().map(|word| (*word).to_owned())
}

fn staged_files(stage: &Path, sources: &[&Path]) -> Vec<String> {
    sources
        .iter()
        .map(|source| {
            stage
                .join(source.file_name().expect("file name"))
                .display()
                .to_string()
        })
        .collect()
}

#[test]
fn pypi_live_upload_refuses_mismatch_and_uploads_copies() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let argv = dir.join("argv");
    let twine = stub_tool(dir, "twine");
    let stage = dir.join("stage");
    let (wheel, bad) = upload_fixture(dir, "pkg-2.0.tar.gz");
    assert_eq!(
        pypi_upload(
            &Env::default(),
            &twine,
            &wheel,
            Some(&bad),
            &PypiUpload {
                stage: &stage,
                registry_url: "https://u",
                token: "tok",
                signer: None
            }
        ),
        1i32
    );
    assert!(!argv.exists());
    let good = dir.join("pkg-1.0.tar.gz");
    fs::write(&good, b"s").expect("sdist");
    assert_eq!(
        pypi_upload(
            &Env::default(),
            &twine,
            &wheel,
            Some(&good),
            &PypiUpload {
                stage: &stage,
                registry_url: "https://u",
                token: "tok",
                signer: None
            }
        ),
        0i32
    );
    let staged = staged_files(&stage, &[&wheel, &good]);
    assert_eq!(
        twine_calls(&argv),
        [
            words(&["check", "--strict"])
                .chain(staged.clone())
                .collect(),
            words(&[
                "upload",
                "--non-interactive",
                "--repository-url",
                "https://u"
            ])
            .chain(staged)
            .collect::<Vec<_>>(),
        ]
    );
    assert!(!stage.exists());
}

#[test]
fn pypi_live_upload_stops_on_failed_check() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let marker = dir.join("uploaded");
    let twine = stub_tool(dir, "twine-check-fails");
    let (wheel, sdist) = upload_fixture(dir, "pkg-1.0.tar.gz");
    let stage = dir.join("stage");
    let code = pypi_upload(
        &Env::default(),
        &twine,
        &wheel,
        Some(&sdist),
        &PypiUpload {
            stage: &stage,
            registry_url: "https://u",
            token: "tok",
            signer: None,
        },
    );
    assert_eq!(code, 1i32);
    assert!(!marker.exists());
}

#[test]
fn pypi_signed_upload_passes_attestations() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let argv = dir.join("argv");
    let twine = stub_tool(dir, "twine");
    let signer = stub_tool(dir, "attest");
    let (wheel, sdist) = upload_fixture(dir, "pkg-1.0.tar.gz");
    let stage = dir.join("stage");
    let code = pypi_upload(
        &Env::default(),
        &twine,
        &wheel,
        Some(&sdist),
        &PypiUpload {
            stage: &stage,
            registry_url: "https://u",
            token: "tok",
            signer: Some(&signer),
        },
    );
    assert_eq!(code, 0i32);
    let staged = staged_files(&stage, &[&wheel, &sdist]);
    let attestations = staged
        .iter()
        .map(|file| format!("{file}.publish.attestation"));
    assert_eq!(
        twine_calls(&argv).get(1),
        Some(
            &words(&[
                "upload",
                "--non-interactive",
                "--repository-url",
                "https://u"
            ])
            .chain(staged.clone())
            .chain(words(&["--attestations"]))
            .chain(attestations)
            .collect()
        )
    );
}

#[test]
fn pypi_only_a_trusted_publishing_token_is_attested() {
    let vars = |key: &str| {
        match key {
            "ACTIONS_ID_TOKEN_REQUEST_URL" => "https://ci/token",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN" => "t",
            "PYPI_API_TOKEN" => "pypi-x",
            _ => "",
        }
        .to_owned()
    };
    let (token, attest) =
        pypi_credentials(pypi_auth(vars), || panic!("a token upload mints nothing"))
            .expect("credentials");
    assert_eq!((token.as_str(), attest), ("pypi-x", false));
    assert_eq!(
        pypi_credentials(PypiAuth::TrustedPublishing, || Ok("m".to_owned())).expect("minted"),
        ("m".to_owned(), true)
    );
}

#[test]
fn pypi_duplicate_version_is_named() {
    let note = pypi_duplicate_note(
        "HTTPError: File Already Exists",
        "pkg.whl",
        "1.0",
        "https://u",
    );
    assert_eq!(
        note.as_deref(),
        Some("pypi_deploy: pkg.whl version 1.0 is already on https://u; upload a new version")
    );
    assert!(pypi_duplicate_note("boom", "pkg.whl", "1.0", "https://u").is_none());
}

#[test]
fn pypi_scrub_hides_the_token() {
    assert_eq!(pypi_scrub(b"a tok b", "tok"), "a [redacted] b");
}

fn upload_fixture_with(dir: &Path, twine: &Path, signer: Option<&Path>) -> i32 {
    let (wheel, sdist) = upload_fixture(dir, "pkg-1.0.tar.gz");
    let stage = dir.join("stage");
    let code = pypi_upload(
        &Env::default(),
        twine,
        &wheel,
        Some(&sdist),
        &PypiUpload {
            stage: &stage,
            registry_url: "https://u",
            token: "pypi-s3cret",
            signer,
        },
    );
    assert!(!stage.exists(), "the staged copies were left behind");
    code
}

#[test]
fn pypi_upload_stops_when_a_file_is_not_signed() {
    for (case, signer_exit) in [
        ("the signer fails", 1i32),
        ("no attestation is written", 0i32),
    ] {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let twine = stub_tool(dir, "twine");
        let signer = sidecar_named(dir, "signer", "", "", signer_exit);
        assert_eq!(
            upload_fixture_with(dir, &twine, Some(&signer)),
            1i32,
            "{case}"
        );
        let sidecar_calls =
            fs::read_to_string(signer.with_extension("calls")).expect("signer calls");
        assert_eq!(sidecar_calls, "sign\n", "{case}");
        let verbs: Vec<Option<String>> = twine_calls(&dir.join("argv"))
            .into_iter()
            .map(|call| call.into_iter().next())
            .collect();
        assert_eq!(verbs, [Some("check".to_owned())], "{case}");
    }
}

#[cfg(unix)]
#[test]
fn pypi_upload_stops_when_a_failed_signer_left_attestations() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let twine = stub_tool(dir, "twine");
    let signer = dir.join("signer");
    dx_testing::executable_script(
        &signer,
        "#!/bin/sh\nshift\nfor file; do : > \"$file.publish.attestation\"; done\nexit 1\n",
    );
    assert_eq!(upload_fixture_with(dir, &twine, Some(&signer)), 1i32);
    assert_eq!(twine_calls(&dir.join("argv")).len(), 1);
}

#[test]
fn pypi_failed_upload_exits_nonzero() {
    for (stderr, exit) in [
        ("HTTPError: 400 File already exists", 1i32),
        ("HTTPError: 503", 3i32),
    ] {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let twine = sidecar_named(dir, "twine", "", "", 0);
        sidecar_reply(&twine, "upload", "", stderr, exit);
        assert_eq!(upload_fixture_with(dir, &twine, None), 1i32, "{stderr}");
        let calls = fs::read_to_string(twine.with_extension("calls")).expect("calls");
        assert_eq!(calls, "check\nupload\n", "{stderr}");
    }
}

#[test]
fn pypi_token_reaches_twine_in_the_environment_only() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let twine = stub_tool(dir, "record-0");
    assert_eq!(upload_fixture_with(dir, &twine, None), 0i32);
    let args = fs::read_to_string(dir.join("args.txt")).expect("args");
    assert_eq!(args.lines().next(), Some("upload"));
    assert!(!args.contains("pypi-s3cret"), "{args}");
    let vars = fs::read_to_string(dir.join("env.txt")).expect("env");
    for line in ["TWINE_USERNAME=__token__", "TWINE_PASSWORD=pypi-s3cret"] {
        assert!(vars.lines().any(|var| var == line), "missing {line}");
    }
}

#[test]
fn a_live_run_of_a_placeholder_version_is_refused() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let wheel = "pkg-0.0.0-py3-none-any.whl";
    fs::write(dir.join(wheel), wheel_bytes(&[])).expect("wheel");
    let argv = ["prog".to_owned(), path_text(&dir.join("out"))];
    assert_refuses_placeholder(
        "pypi::tests::upload::a_live_run_of_a_placeholder_version_is_refused",
        &PYPI_GATE,
        "0.0.0",
        dir,
        |env| pypi_main(env, wheel, "", "pkg", "https://pypi.invalid", &argv),
    );
}

#[test]
fn pypi_live_run_uploads_only_with_approval() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let runfiles = dir.join("runfiles");
    fs::create_dir_all(&runfiles).expect("runfiles");
    let (wheel, sdist) = upload_fixture(&runfiles, "pkg-1.0.tar.gz");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    drop(stub_tool(&bin, "twine"));
    let rloc = |path: &Path| {
        path.file_name()
            .expect("file name")
            .to_string_lossy()
            .into_owned()
    };
    let run = |approved: &str| {
        pypi_main(
            &fake_env(&[
                ("RUNFILES_DIR", Some(&path_text(&runfiles))),
                ("PATH", Some(&path_text(&bin))),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("PYPI_PUBLISH_APPROVED", Some(approved)),
                ("PYPI_API_TOKEN", Some("pypi-s3cret")),
            ]),
            &rloc(&wheel),
            &rloc(&sdist),
            "pkg",
            "https://u",
            &["prog".to_owned(), path_text(&dir.join("out"))],
        )
    };
    let log = bin.join("argv");
    assert_eq!(run(""), 1i32);
    assert!(!log.exists(), "twine ran without approval");
    assert_eq!(run("1"), 0i32);
    let verbs: Vec<Option<String>> = twine_calls(&log)
        .into_iter()
        .map(|call| call.into_iter().next())
        .collect();
    assert_eq!(verbs, [Some("check".to_owned()), Some("upload".to_owned())]);
}
