use super::upload_fixture;
use crate::Env;
use crate::pypi::auth::{PypiAuth, pypi_auth, pypi_credentials, pypi_scrub};
use crate::pypi::upload::{PypiUpload, pypi_duplicate_note, pypi_upload};
use crate::test_support::{scratch_dir, stub_tool};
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
fn pypi_token_upload_is_not_attested() {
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
    let scratch = scratch_dir();
    let dir = scratch.path();
    let argv = dir.join("argv");
    let twine = stub_tool(dir, "twine");
    let (wheel, sdist) = upload_fixture(dir, "pkg-1.0.tar.gz");
    let code = pypi_upload(
        &Env::default(),
        &twine,
        &wheel,
        Some(&sdist),
        &PypiUpload {
            stage: &dir.join("stage"),
            registry_url: "https://u",
            token: &token,
            signer: None,
        },
    );
    assert_eq!(code, 0i32);
    let lines = fs::read_to_string(&argv).expect("argv");
    let upload = lines.lines().nth(1).expect("upload line");
    assert!(!upload.contains("--attestations"), "{upload}");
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
    assert_eq!(pypi_scrub(b"a tok b", "tok"), "a [redacted] b");
}
