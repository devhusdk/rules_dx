use super::{cpp_rust, good_evidence, manifest_for, probe_manifest_json, probe_record, verify};
use crate::constants::REQUIRED_PROBES;
use crate::evidence::verify_evidence;
use crate::manifest::{Manifest, failure_probe_name, parse_manifest};
use crate::probes::probe_expectation;
use dx_digest::sha256_hex;
use dx_path::host::Os;
use serde_json::{Value, json};
use std::path::Path;

#[test]
fn verify_accepts_complete_current_evidence() {
    verify(&good_evidence()).unwrap();
}

#[test]
fn verify_rejects_stale_dirty_or_foreign_evidence() {
    let mut stale = good_evidence();
    stale["rules_dx"]["commit"] = json!("old");
    assert!(verify(&stale).unwrap_err().contains("stale"));
    let mut dirty = good_evidence();
    dirty["rules_dx"]["dirty"] = json!(true);
    assert!(verify(&dirty).unwrap_err().contains("uncommitted"));
    let mut foreign = good_evidence();
    foreign["qualification"] = json!("//other:qualification");
    assert!(
        verify(&foreign)
            .unwrap_err()
            .contains("want //tools/testing/hermetic:cpp_rust")
    );
    let mut schema = good_evidence();
    schema["schema"] = json!("dx.hermetic.v0");
    assert!(verify(&schema).unwrap_err().contains("schema"));
    let mut failed = good_evidence();
    failed["result"] = json!("failed");
    assert!(verify(&failed).unwrap_err().contains("result"));
    let mut hostless = good_evidence();
    hostless["host"]["kernel"] = json!("");
    assert!(verify(&hostless).unwrap_err().contains("host kernel"));
}

#[test]
fn verify_rejects_missing_or_broken_probes() {
    for name in REQUIRED_PROBES {
        let mut missing = good_evidence();
        missing["probes"]
            .as_array_mut()
            .unwrap()
            .retain(|probe| probe["name"] != *name);
        assert_eq!(
            verify(&missing).unwrap_err(),
            format!("evidence is missing required probe {name}")
        );
    }
    let mut wrong = good_evidence();
    wrong["probes"][4]["verdict"] = json!("wrong");
    assert!(verify(&wrong).unwrap_err().contains("did not hold"));
    let mut online = good_evidence();
    online["probes"][1]["network"] = json!("allowed");
    assert!(verify(&online).unwrap_err().contains("ran with network"));
}

fn with_probe(name: &str, field: &str, value: Value) -> Value {
    let mut evidence = good_evidence();
    let probe = evidence["probes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|probe| probe["name"] == name)
        .unwrap();
    probe[field] = value;
    evidence
}

#[test]
fn verify_rejects_probes_that_recorded_the_wrong_expectation() {
    for name in ["ambient_tool", "network", "home_config", "cache_miss"] {
        for (field, value) in [("expect", json!("pass")), ("marker", json!(""))] {
            let flipped = with_probe(name, field, value);
            assert!(verify(&flipped).unwrap_err().contains("recorded expect"));
        }
    }
    let control = with_probe("home_config_control", "expect", json!("fail"));
    assert!(verify(&control).unwrap_err().contains("recorded expect"));
}

#[test]
fn verify_rejects_evidence_for_other_languages() {
    let mut other = good_evidence();
    other["languages"] = json!(["cpp"]);
    assert!(verify(&other).unwrap_err().contains("languages"));
    let mut none = good_evidence();
    none["languages"] = json!(null);
    assert!(verify(&none).unwrap_err().contains("languages"));
    assert!(
        verify_evidence(
            &good_evidence(),
            "abc123",
            &manifest_for("//tools/testing/hermetic:cpp_rust", &[])
        )
        .is_err()
    );
}

#[test]
fn verify_rejects_missing_or_inconsistent_artifacts() {
    let mut none = good_evidence();
    none["artifacts"] = json!([]);
    assert!(verify(&none).unwrap_err().contains("no built artifacts"));
    let mut undigested = good_evidence();
    undigested["artifacts"][0]["sha256"] = json!("abc");
    assert!(verify(&undigested).unwrap_err().contains("no sha256"));
    let mut mismatch = good_evidence();
    mismatch["target"]["machines"] = json!(["aarch64"]);
    assert!(verify(&mismatch).unwrap_err().contains("disagree"));
    let mut foreign = good_evidence();
    foreign["artifacts"][0]["machine"] = json!(null);
    foreign["target"]["machines"] = json!([]);
    assert!(
        verify(&foreign)
            .unwrap_err()
            .contains("no native artifact machine")
    );
}

#[test]
fn verify_accepts_machine_free_artifacts_for_managed_languages() {
    let mut beam = good_evidence();
    beam["qualification"] = json!("//tools/testing/hermetic:elixir");
    beam["languages"] = json!(["elixir"]);
    beam["artifacts"] = json!([
        {"path": "bazel-out/k8-fastbuild/bin/app.beam", "sha256": sha256_hex(b"beam"), "machine": null},
    ]);
    beam["target"]["machines"] = json!([]);
    verify_evidence(
        &beam,
        "abc123",
        &manifest_for("//tools/testing/hermetic:elixir", &["elixir"]),
    )
    .unwrap();
}

#[test]
fn verify_accepts_tool_only_msix_evidence() {
    let mut msix = good_evidence();
    msix["qualification"] = json!("//tools/testing/hermetic:msix");
    msix["languages"] = json!(["msix"]);
    msix["artifacts"] = json!([
        {"path": "bazel-out/k8-fastbuild/bin/app/tools_test", "sha256": sha256_hex(b"sh"), "machine": null},
    ]);
    msix["target"]["machines"] = json!([]);
    verify_evidence(
        &msix,
        "abc123",
        &manifest_for("//tools/testing/hermetic:msix", &["msix"]),
    )
    .unwrap();
}

fn compiler_manifest() -> Manifest {
    Manifest {
        compiler: Some(("gcc".to_owned(), "GCC: (GNU) 16.2.0".to_owned())),
        ..cpp_rust()
    }
}

#[test]
fn verify_checks_the_compiler_that_built_each_artifact() {
    let mut ev = good_evidence();
    ev["artifacts"][0]["producers"] = json!(["GCC: (GNU) 15.1.0", "GCC: (GNU) 16.2.0"]);
    verify_evidence(&ev, "abc123", &compiler_manifest()).unwrap();

    ev["artifacts"][0]["producers"] = json!(["clang version 23.1.2"]);
    let err = verify_evidence(&ev, "abc123", &compiler_manifest()).unwrap_err();
    assert!(err.contains("not built by gcc"), "{err}");
    assert!(err.contains("clang version 23.1.2"), "{err}");

    ev["artifacts"][0]["producers"] = json!([]);
    let unproven_err = verify_evidence(&ev, "abc123", &compiler_manifest()).unwrap_err();
    assert!(unproven_err.contains("unproven"), "{unproven_err}");
}

fn appimage_evidence() -> Value {
    let mut ev = good_evidence();
    ev["qualification"] = json!("//tools/testing/hermetic:appimage");
    ev["languages"] = json!(["appimage"]);
    ev["artifacts"] = json!([
        {"path": "bazel-out/k8-fastbuild/bin/app/dxappimage.AppImage", "sha256": sha256_hex(b"img"), "machine": null},
    ]);
    ev["target"]["machines"] = json!([]);
    ev
}

#[test]
fn verify_requires_a_native_machine_for_appimage() {
    let err = verify_evidence(
        &appimage_evidence(),
        "abc123",
        &manifest_for("//tools/testing/hermetic:appimage", &["appimage"]),
    )
    .unwrap_err();
    assert!(err.contains("no native artifact machine"), "{err}");
}

#[test]
fn verify_accepts_appimage_evidence_with_an_elf_machine() {
    let mut ev = appimage_evidence();
    ev["artifacts"][0]["machine"] = json!("x86_64");
    ev["target"]["machines"] = json!(["x86_64"]);
    verify_evidence(
        &ev,
        "abc123",
        &manifest_for("//tools/testing/hermetic:appimage", &["appimage"]),
    )
    .unwrap();
}

fn c_fixture() -> Manifest {
    manifest_for("//tools/testing/hermetic:c_fixture", &["c"])
}

fn c_fixture_evidence() -> Value {
    let manifest = c_fixture();
    let mut evidence = good_evidence();
    evidence["qualification"] = json!(manifest.label);
    evidence["languages"] = json!(["c"]);
    evidence
}

#[test]
fn c_evidence_needs_a_native_artifact_machine() {
    let manifest = c_fixture();
    verify_evidence(&c_fixture_evidence(), "abc123", &manifest).unwrap();
    let mut foreign = c_fixture_evidence();
    foreign["artifacts"][0]["machine"] = json!(null);
    foreign["target"]["machines"] = json!([]);
    assert!(
        verify_evidence(&foreign, "abc123", &manifest)
            .unwrap_err()
            .contains("no native artifact machine")
    );
}

#[test]
fn macos_evidence_is_checked_against_macos_markers() {
    let manifest = cpp_rust();
    let mut evidence = good_evidence();
    evidence["exec"]["os"] = json!("macos");
    evidence["host"]["os"] = json!("macos");
    for probe in evidence["probes"].as_array_mut().unwrap() {
        let name = probe["name"].as_str().unwrap().to_owned();
        probe["marker"] = json!(probe_expectation(&name, Os::Macos).1);
    }
    verify_evidence(&evidence, "abc123", &manifest).unwrap();
    let mut stale = evidence.clone();
    stale["exec"]["os"] = json!("linux");
    assert!(verify_evidence(&stale, "abc123", &manifest).is_err());
    let linux = good_evidence();
    verify_evidence(&linux, "abc123", &manifest).expect("expected success");
}

fn fetch_fails_fixture() -> (Manifest, Value) {
    let mut json = probe_manifest_json();
    json["fetch_fails"] = json!(true);
    json["coverage"] = json!([]);
    json["covered"] = json!([]);
    let manifest = parse_manifest(&json.to_string(), Path::new("/")).unwrap();
    let probes: Vec<Value> = manifest
        .failures
        .iter()
        .map(|entry| {
            let (label, marker) = (&entry.0, &entry.1);
            probe_record(
                &failure_probe_name(label),
                "fail",
                marker,
                "denied",
                &["build", "--", label],
            )
        })
        .collect();
    let mut evidence = good_evidence();
    evidence["qualification"] = json!(manifest.label);
    evidence["languages"] = json!(manifest.languages);
    evidence["probes"] = json!(probes);
    evidence["downloads"] = json!([]);
    (manifest, evidence)
}

#[test]
fn fetch_fails_needs_only_the_failure_probes() {
    let (manifest, evidence) = fetch_fails_fixture();
    assert!(manifest.fetch_fails);
    verify_evidence(&evidence, "abc123", &manifest).unwrap();
}

#[test]
fn fetch_fails_rejects_a_download() {
    let (manifest, mut evidence) = fetch_fails_fixture();
    evidence["downloads"] = json!([["https://example.com/a.tar.xz", "00"]]);
    let err = verify_evidence(&evidence, "abc123", &manifest).unwrap_err();
    assert!(err.contains("downloaded"), "{err}");
}
