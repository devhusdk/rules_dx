use super::fixtures::{FAKE_SECRET, oci_save};
use crate::http;
use crate::oci::OciPush;
use crate::oci::OciSign;
use crate::oci::oci_live_push_to;
use crate::oci::oci_sign_plan_lines;
use crate::registry;
#[cfg(unix)]
use crate::signing;
use crate::signing::CosignPin;
use crate::signing::SignIdentity;
use crate::test_support::FakeConfig;
use crate::test_support::FakeRegistry;
use crate::test_support::oci_test_layer;
use crate::test_support::scratch_dir;
use crate::test_support::stub_tool;
#[cfg(unix)]
use dx_testing::CommandExt as _;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
#[cfg(unix)]
use std::process;

struct SignedPush {
    code: i32,
    digest: String,
    docker_config: String,
    log: String,
    outdir: PathBuf,
    sbom: PathBuf,
}

#[test]
fn oci_sign_plan_lines_name_the_two_cosign_commands() {
    let reference = "ghcr.io/o/app@sha256:ab";
    let key = oci_sign_plan_lines(
        "auto",
        Some(&SignIdentity::Key),
        reference,
        Some("s.spdx.json"),
        "",
    )
    .join("\n");
    assert!(key.contains("COSIGN_KEY"), "{key}");
    let sign = key
        .lines()
        .find(|line| line.contains("cosign sign "))
        .expect("sign line");
    assert!(sign.ends_with(reference), "{sign}");
    let attest = key
        .lines()
        .find(|line| line.contains("cosign attest "))
        .expect("attest line");
    assert!(attest.contains("--predicate s.spdx.json"), "{attest}");
    assert!(attest.ends_with(reference), "{attest}");
    let none = oci_sign_plan_lines("auto", None, reference, None, "ghcr.io/o/sigs").join("\n");
    assert!(none.contains("cosign sign"), "{none}");
    assert!(!none.contains("cosign attest"), "{none}");
    assert!(none.contains("ghcr.io/o/sigs"), "{none}");
    let off = oci_sign_plan_lines("off", None, reference, None, "").join("\n");
    assert!(off.contains("sign: off"), "{off}");
    assert!(!off.contains("cosign"), "{off}");
}

fn oci_signed_push(scratch: &Path, sign_exit: u8) -> SignedPush {
    let (image, _) = oci_save(
        scratch,
        "image.tar.gz",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    let log = scratch.join("cosign.log");
    let seen = scratch.join("docker_config.seen");
    let cosign = stub_tool(scratch, &format!("cosign-{sign_exit}"));
    let sha256 = dx_digest::sha256_file_hex(&cosign).expect("hash");
    let sbom = scratch.join("s.spdx.json");
    fs::write(&sbom, "{}").expect("sbom");
    let fake = FakeRegistry::start(FakeConfig::default());
    let target = registry::RegistryRef {
        endpoint: registry::Endpoint::for_test(&fake.origin),
        name: "demo/app".to_owned(),
    };
    let outdir = scratch.join("live");
    fs::create_dir_all(&outdir).expect("outdir");
    let cosign_path = cosign.to_string_lossy().into_owned();
    let code = oci_live_push_to(
        &http::test_client(),
        &target,
        &image,
        &outdir,
        &OciPush {
            registry: "registry.invalid",
            repository: "demo/app",
            tag: "1.2.3",
            platform: "linux/amd64",
            creds: registry::Credentials {
                user: "me",
                secret: FAKE_SECRET,
            },
            sign: Some(OciSign {
                pin: CosignPin {
                    path: &cosign_path,
                    version: "v0.0.1",
                    sha256: &sha256,
                },
                identity: &SignIdentity::Key,
                sbom: Some(&sbom),
            }),
        },
    );
    let digest = fake
        .requests()
        .last()
        .expect("manifest")
        .body_digest
        .clone();
    SignedPush {
        code,
        digest,
        docker_config: fs::read_to_string(&seen)
            .unwrap_or_default()
            .trim()
            .to_owned(),
        log: fs::read_to_string(&log).unwrap_or_default(),
        outdir,
        sbom,
    }
}

fn assert_login_cleaned_up(push: &SignedPush) {
    assert!(!push.docker_config.is_empty(), "cosign ran with a login");
    let docker_config = Path::new(&push.docker_config);
    assert!(
        !docker_config.starts_with(&push.outdir),
        "{} is inside outdir",
        docker_config.display()
    );
    assert!(
        !docker_config.exists(),
        "{} was left behind",
        docker_config.display()
    );
    for entry in walk_files(&push.outdir) {
        let body = fs::read(&entry).expect("read outdir file");
        assert!(
            !String::from_utf8_lossy(&body).contains("\"auths\""),
            "{} holds a docker login",
            entry.display()
        );
    }
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            files.extend(walk_files(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[test]
fn oci_live_push_signs_and_attests_the_pushed_digest() {
    let scratch = scratch_dir();
    let push = oci_signed_push(scratch.path(), 0u8);
    assert_eq!(push.code, 0i32);
    let reference = format!("registry.invalid/demo/app@{}", push.digest);
    let lines: Vec<&str> = push.log.lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("sign "), "{lines:?}");
    assert!(lines[0].ends_with(&reference), "{lines:?}");
    assert!(lines[1].starts_with("attest "), "{lines:?}");
    assert!(
        lines[1].contains(&format!("--predicate {}", push.sbom.display())),
        "{lines:?}"
    );
    assert!(lines[1].ends_with(&reference), "{lines:?}");
    assert_login_cleaned_up(&push);
}

#[test]
fn oci_live_push_removes_the_login_when_signing_fails() {
    let scratch = scratch_dir();
    let push = oci_signed_push(scratch.path(), 1u8);
    assert_eq!(push.code, 1i32);
    let reference = format!("registry.invalid/demo/app@{}", push.digest);
    let lines: Vec<&str> = push.log.lines().collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("sign "), "{lines:?}");
    assert!(lines[0].ends_with(&reference), "{lines:?}");
    assert_login_cleaned_up(&push);
}

#[cfg(unix)]
fn run_cosign(cosign: &Path, args: &[&str], home: &Path) -> Result<String, String> {
    let mut command = process::Command::new(cosign);
    let out = dx_testing::hermetic_env(&mut command, home)
        .args(args)
        .env("COSIGN_PASSWORD", "")
        .env("DOCKER_CONFIG", home)
        .run_output()
        .map_err(|error| format!("spawn cosign: {error}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!("cosign {}: {text}", args.join(" ")))
    }
}

#[cfg(unix)]
fn verify_pushed_signatures(
    cosign: &Path,
    home: &Path,
    fake: &FakeRegistry,
    host: &str,
    public: &Path,
) {
    let digest = fake
        .requests()
        .into_iter()
        .find(|request| request.method == "PUT" && request.path.contains("/manifests/1.2.3"))
        .expect("tag push")
        .body_digest;
    let reference = format!("{host}/demo/app@{digest}");
    let public_key = public.to_str().expect("utf8");
    let verify = [
        "verify",
        "--key",
        public_key,
        "--insecure-ignore-tlog=true",
        &reference,
    ];
    drop(run_cosign(cosign, &verify, home).expect("cosign verify"));
    let attestation = [
        "verify-attestation",
        "--type",
        "spdxjson",
        "--key",
        public_key,
        "--insecure-ignore-tlog=true",
        &reference,
    ];
    drop(run_cosign(cosign, &attestation, home).expect("cosign verify-attestation"));
    let other = home.join("other");
    drop(
        run_cosign(
            cosign,
            &[
                "generate-key-pair",
                "--output-key-prefix",
                other.to_str().expect("utf8"),
            ],
            home,
        )
        .expect("generate-key-pair"),
    );
    let wrong_key = home.join("other.pub");
    let wrong = [
        "verify",
        "--key",
        wrong_key.to_str().expect("utf8"),
        "--insecure-ignore-tlog=true",
        &reference,
    ];
    drop(run_cosign(cosign, &wrong, home).expect_err("wrong key must not verify"));
}

#[cfg(unix)]
#[test]
fn oci_live_push_signature_and_attestation_verify_with_pinned_cosign() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let cosign = dx_testing::env_file("DX_COSIGN_BIN");
    let home = dir.join("home");
    fs::create_dir_all(&home).expect("home");
    let prefix = dir.join("k");
    drop(
        run_cosign(
            &cosign,
            &[
                "generate-key-pair",
                "--output-key-prefix",
                prefix.to_str().expect("utf8"),
            ],
            &home,
        )
        .expect("generate-key-pair"),
    );
    let public = dir.join("k.pub");
    let offline = dir.join("cosign-offline");
    let script = format!(
        "export COSIGN_KEY=\"$(cat '{1}')\" COSIGN_PASSWORD='' HOME='{2}'\ncase \"$1\" in sign|attest) exec '{0}' \"$@\" --use-signing-config=false --tlog-upload=false ;; esac\nexec '{0}' \"$@\"\n",
        cosign.display(),
        dir.join("k.key").display(),
        home.display()
    );
    dx_testing::shell_script(&offline, &script);
    let sha256 = dx_digest::sha256_file_hex(&offline).expect("hash");
    let version_text = run_cosign(&cosign, &["version"], &home).expect("version");
    let version = signing::cosign_git_version(&version_text)
        .expect("GitVersion")
        .to_owned();
    let (image, _) = oci_save(dir, "image.tar.gz", &[oci_test_layer(true)], "linux/amd64");
    let sbom = dir.join("s.spdx.json");
    fs::write(
        &sbom,
        r#"{"spdxVersion":"SPDX-2.3","dataLicense":"CC0-1.0","SPDXID":"SPDXRef-DOCUMENT","name":"demo","documentNamespace":"https://example.invalid/demo","creationInfo":{"created":"2026-01-01T00:00:00Z","creators":["Tool: dx"]},"packages":[]}"#,
    )
    .expect("sbom");
    let fake = FakeRegistry::start(FakeConfig::default());
    let host = fake.origin.trim_start_matches("http://").to_owned();
    let target = registry::RegistryRef {
        endpoint: registry::Endpoint::for_test(&fake.origin),
        name: "demo/app".to_owned(),
    };
    let live = dir.join("live");
    fs::create_dir_all(&live).expect("outdir");
    let offline_path = offline.to_string_lossy().into_owned();
    let code = {
        oci_live_push_to(
            &http::test_client(),
            &target,
            &image,
            &live,
            &OciPush {
                registry: &host,
                repository: "demo/app",
                tag: "1.2.3",
                platform: "linux/amd64",
                creds: registry::Credentials {
                    user: "me",
                    secret: FAKE_SECRET,
                },
                sign: Some(OciSign {
                    pin: CosignPin {
                        path: &offline_path,
                        version: &version,
                        sha256: &sha256,
                    },
                    identity: &SignIdentity::Key,
                    sbom: Some(&sbom),
                }),
            },
        )
    };
    assert_eq!(code, 0i32);
    verify_pushed_signatures(&cosign, &home, &fake, &host, &public);
}
