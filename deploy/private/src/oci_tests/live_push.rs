use super::fixtures::{FAKE_SECRET, oci_save};
use super::layout::oci_layout_json;
use crate::Env;
use crate::http;
use crate::oci::OciChecks;
use crate::oci::OciPush;
use crate::oci::OciTarget;
use crate::oci::oci_build_layout;
use crate::oci::oci_declared_image_id;
use crate::oci::oci_live_push_to;
use crate::oci::oci_main;
#[cfg(unix)]
use crate::oci_scan::ScanMode;
use crate::registry;
#[cfg(unix)]
use crate::signing::ImageSigning;
use crate::test_support::FAKE_TOKEN;
use crate::test_support::FakeChallenge;
use crate::test_support::FakeConfig;
use crate::test_support::FakeRegistry;
use crate::test_support::HangupServer;
use crate::test_support::oci_test_layer;
use crate::test_support::scratch_dir;
use dx_testing::CommandExt as _;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::process;

fn fake_live_push(fake: &FakeRegistry, image: &Path, outdir: &Path, platform: &str) -> i32 {
    let target = registry::RegistryRef {
        endpoint: registry::Endpoint::for_test(&fake.origin),
        name: "demo/app".to_owned(),
    };
    oci_live_push_to(
        &http::test_client(),
        &target,
        image,
        outdir,
        &OciPush {
            registry: "registry.invalid",
            repository: "demo/app",
            tag: "1.2.3",
            platform,
            creds: registry::Credentials {
                user: "me",
                secret: FAKE_SECRET,
            },
            sign: None,
        },
    )
}

#[test]
fn oci_live_push_pushes_the_staged_layout_digest() {
    let scratch = scratch_dir();
    let (image, id) = oci_save(
        scratch.path(),
        "image.tar.gz",
        &[oci_test_layer(false), oci_test_layer(true)],
        "linux/amd64",
    );
    let dry = scratch.path().join("dry");
    fs::create_dir_all(&dry).expect("outdir");
    let layout = oci_build_layout(
        &image,
        &dry,
        "registry.invalid",
        "demo/app",
        "1.2.3",
        "linux/amd64",
    )
    .expect("layout");
    let (manifest, _) = oci_layout_json(&layout);
    assert_eq!(manifest["config"]["digest"].as_str(), Some(id.as_str()));
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(layout.join("index.json")).expect("index"))
            .expect("index json");
    let staged = index["manifests"][0]["digest"]
        .as_str()
        .expect("digest")
        .to_owned();
    let fake = FakeRegistry::start(FakeConfig {
        challenge: FakeChallenge::Bearer,
        ..FakeConfig::default()
    });
    let live = scratch.path().join("live");
    fs::create_dir_all(&live).expect("outdir");
    assert_eq!(fake_live_push(&fake, &image, &live, "linux/amd64"), 0i32);
    let requests = fake.requests();
    let manifest_put = requests.last().expect("manifest");
    assert_eq!(manifest_put.path, "/v2/demo/app/manifests/1.2.3");
    assert_eq!(manifest_put.body_digest, staged);
    let blobs: Vec<&str> = requests
        .iter()
        .filter(|request| request.method == "PUT" && request.path.contains("/blobs/uploads/"))
        .map(|request| request.body_digest.as_str())
        .collect();
    assert!(blobs.contains(&id.as_str()), "{blobs:?}");
}

#[test]
fn oci_live_push_rejects_what_the_layout_rejects() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false)];
    let (arm, _) = oci_save(scratch.path(), "arm.tar", &layers, "linux/arm64");
    let (tgz, _) = oci_save(scratch.path(), "image.tgz", &layers, "linux/amd64");
    let (amd, _) = oci_save(scratch.path(), "amd.tar", &layers, "linux/amd64");
    let cases = [
        ("arm64 image", &arm, "linux/amd64"),
        ("tgz suffix", &tgz, "linux/amd64"),
        ("s390x platform", &amd, "linux/s390x"),
    ];
    let fake = FakeRegistry::start(FakeConfig::default());
    for (name, image, platform) in cases {
        let outdir = scratch.path().join(name.replace(' ', "_"));
        fs::create_dir_all(&outdir).expect("outdir");
        let layout = oci_build_layout(
            image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.2.3",
            platform,
        )
        .expect_err(name);
        assert_eq!(
            layout.kind(),
            io::ErrorKind::InvalidInput,
            "{name}: {layout}"
        );
        assert_eq!(
            fs::read_dir(&outdir).expect("read outdir").count(),
            0,
            "{name}"
        );
        let declared = oci_declared_image_id(image, platform)
            .expect_err(name)
            .to_string();
        if name == "arm64 image" {
            assert!(layout.to_string().contains("linux/arm64"), "{layout}");
            assert!(declared.contains("linux/arm64"), "{declared}");
        }
        assert_eq!(
            fake_live_push(&fake, image, &outdir, platform),
            1i32,
            "{name}"
        );
        assert!(fake.requests().is_empty(), "{name}");
    }
    let outdir = scratch.path().join("arm_ok");
    fs::create_dir_all(&outdir).expect("outdir");
    assert_eq!(fake_live_push(&fake, &arm, &outdir, "linux/arm64"), 0i32);
    assert!(!fake.requests().is_empty());
}

#[test]
fn oci_live_push_stops_before_manifest_on_blob_failure() {
    let scratch = scratch_dir();
    let (image, _) = oci_save(
        scratch.path(),
        "image.tar",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    let fake = FakeRegistry::start(FakeConfig {
        fail: vec![("PUT".to_owned(), "/blobs/uploads/".to_owned(), 500u16)],
        ..FakeConfig::default()
    });
    assert_eq!(
        fake_live_push(&fake, &image, scratch.path(), "linux/amd64"),
        1i32
    );
    let requests = fake.requests();
    assert!(
        requests
            .iter()
            .any(|request| request.path.contains("/blobs/uploads/"))
    );
    assert!(
        requests
            .iter()
            .all(|request| !request.path.contains("/manifests/"))
    );
}

fn live_main(dir: &Path, host: &str, tag: &str, checks: &OciChecks, vars: &[(&str, &str)]) -> i32 {
    let runfiles = dx_testing::path_text(dir);
    let env: Env = [("DX_DEPLOY_LIVE", "1"), ("RUNFILES_DIR", &runfiles)]
        .iter()
        .chain(vars)
        .copied()
        .collect();
    let target = OciTarget {
        registry: host,
        repository: "demo/app",
        tag,
        platform: "linux/amd64",
    };
    let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
    oci_main(&env, "image.tar", &target, checks, &argv)
}

const APPROVED: [(&str, &str); 3] = [
    ("OCI_PUBLISH_APPROVED", "1"),
    ("OCI_API_USER", "me"),
    ("OCI_API_TOKEN", FAKE_SECRET),
];

#[test]
fn a_live_run_reaches_the_registry_only_when_every_gate_passes() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false)];
    drop(oci_save(
        scratch.path(),
        "image.tar",
        &layers,
        "linux/amd64",
    ));
    let server = HangupServer::start();
    let launch = |tag: &str, vars: &[(&str, &str)]| {
        live_main(
            scratch.path(),
            &server.host,
            tag,
            &OciChecks::default(),
            vars,
        )
    };
    for missing in 0..APPROVED.len() {
        let mut vars = APPROVED.to_vec();
        let (name, _) = vars.remove(missing);
        assert_eq!(launch("1.2.3", &vars), 1, "without {name}");
        assert!(!server.reached(), "without {name}");
    }
    assert_eq!(launch("0.0.0", &APPROVED), 1);
    assert!(!server.reached());
    assert_eq!(launch("1.2.3", &APPROVED), 1);
    assert!(server.reached());
}

#[cfg(unix)]
#[test]
fn an_image_that_fails_a_check_never_reaches_the_registry() {
    const FINDING: &str = r#"{"Results":[{"Vulnerabilities":[{"VulnerabilityID":"CVE-2024-0001","PkgName":"openssl","InstalledVersion":"1.0","Severity":"HIGH"}]}]}"#;
    let scratch = scratch_dir();
    let dir = scratch.path();
    let layers = [oci_test_layer(false)];
    drop(oci_save(dir, "image.tar", &layers, "linux/amd64"));
    let trivy = dir.join("trivy");
    let trivy_text = dx_testing::path_text(&trivy);
    let signing = |mode: &str| ImageSigning {
        cosign_rloc: "absent-cosign".to_owned(),
        mode: mode.to_owned(),
        ..ImageSigning::default()
    };
    let key = [("COSIGN_KEY", "k")];
    let clean = r#"{"Results":[]}"#;
    for (name, scan, report, sign, extra, reached) in [
        ("finding", ScanMode::Fail, FINDING, "off", &[][..], false),
        ("broken scan", ScanMode::Fail, "{", "off", &[], false),
        ("clean", ScanMode::Fail, clean, "off", &[], true),
        ("warning", ScanMode::Warn, FINDING, "off", &[], true),
        ("no identity", ScanMode::Off, clean, "required", &[], false),
        ("no cosign", ScanMode::Off, clean, "required", &key, false),
    ] {
        dx_testing::executable_script(&trivy, &format!("#!/bin/sh\ncat <<'EOF'\n{report}\nEOF\n"));
        let checks = OciChecks {
            scan,
            signing: signing(sign),
            ..OciChecks::default()
        };
        let vars = [
            &APPROVED,
            &[("DX_TRIVY_BIN", trivy_text.as_str())][..],
            extra,
        ]
        .concat();
        let server = HangupServer::start();
        assert_eq!(live_main(dir, &server.host, "1.2.3", &checks, &vars), 1);
        assert_eq!(server.reached(), reached, "{name}");
    }
}

#[test]
fn oci_live_push_output_has_no_credentials() {
    const CHILD: &str = "DX_OCI_LIVE_PUSH_CHILD";
    if env::var_os(CHILD).is_some() {
        let scratch = scratch_dir();
        let (image, _) = oci_save(
            scratch.path(),
            "image.tar",
            &[oci_test_layer(false)],
            "linux/amd64",
        );
        for (challenge, secret) in [
            (FakeChallenge::Bearer, FAKE_SECRET),
            (FakeChallenge::Bearer, "wrong"),
            (FakeChallenge::Basic, "wrong"),
        ] {
            let fake = FakeRegistry::start(FakeConfig {
                challenge,
                secret: secret.to_owned(),
                ..FakeConfig::default()
            });
            let code = fake_live_push(&fake, &image, scratch.path(), "linux/amd64");
            assert_eq!(code, i32::from(secret != FAKE_SECRET));
        }
        return;
    }
    let run = process::Command::new(env::current_exe().expect("test binary"))
        .args([
            "oci::tests::live_push::oci_live_push_output_has_no_credentials",
            "--exact",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .run_output()
        .expect("spawn child");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(run.status.success(), "{text}");
    assert!(text.contains("oci_deploy: pushed registry.invalid/demo/app:1.2.3@sha256:"));
    assert!(text.contains(registry::OCI_BAD_CREDENTIALS), "{text}");
    let basic = http::basic_auth("me", FAKE_SECRET);
    for secret in [
        FAKE_SECRET,
        FAKE_TOKEN,
        basic.as_str(),
        basic.get(6..).expect("string slice within bounds"),
    ] {
        assert!(!text.contains(secret), "{text}");
    }
}
