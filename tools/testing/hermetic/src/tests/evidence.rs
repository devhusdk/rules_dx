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

fn edited(edit: impl FnOnce(&mut Value)) -> Value {
    let mut evidence = good_evidence();
    edit(&mut evidence);
    evidence
}

fn macos_evidence() -> Value {
    edited(|evidence| {
        evidence["exec"]["os"] = json!("macos");
        evidence["host"]["os"] = json!("macos");
        for probe in evidence["probes"].as_array_mut().unwrap() {
            let name = probe["name"].as_str().unwrap().to_owned();
            probe["marker"] = json!(probe_expectation(&name, Os::Macos).1);
        }
    })
}

fn without_machine(evidence: &mut Value) {
    evidence["artifacts"][0]["machine"] = json!(null);
    evidence["target"]["machines"] = json!([]);
}

#[test]
fn verify_names_what_each_rejected_evidence_got_wrong() {
    let compiled_by =
        |producers: Value| edited(|evidence| evidence["artifacts"][0]["producers"] = producers);
    let mut cases: Vec<(String, Value, Manifest, String)> = vec![
        ("stale commit", edited(|ev| ev["rules_dx"]["commit"] = json!("old")), cpp_rust(), "evidence is stale: it records commit \"old\", want \"abc123\""),
        (
            "dirty tree",
            edited(|ev| {
                ev["rules_dx"]["dirty"] = json!(true);
                ev["rules_dx"]["changes"] = json!(" M cli/cli/src/main.rs\n");
            }),
            cpp_rust(),
            "evidence came from a tree with uncommitted changes: \" M cli/cli/src/main.rs\\n\""),
        (
            "other qualification",
            edited(|ev| ev["qualification"] = json!("//other:qualification")),
            cpp_rust(),
            "evidence describes \"//other:qualification\", want \"//tools/testing/hermetic:cpp_rust\"",
        ),
        ("old schema", edited(|ev| ev["schema"] = json!("dx.hermetic.v0")), cpp_rust(), "evidence schema must be dx.hermetic.v1"),
        ("failed result", edited(|ev| ev["result"] = json!("failed")), cpp_rust(), "evidence result is \"failed\""),
        ("no host kernel", edited(|ev| ev["host"]["kernel"] = json!("")), cpp_rust(), "evidence names no host kernel"),
        (
            "probe verdict that did not hold",
            edited(|ev| ev["probes"][4]["verdict"] = json!("wrong")),
            cpp_rust(),
            "required probe network did not hold",
        ),
        (
            "probe that ran with network",
            edited(|ev| ev["probes"][1]["network"] = json!("allowed")),
            cpp_rust(),
            "required probe hermetic_test ran with network",
        ),
        ("other languages", edited(|ev| ev["languages"] = json!(["cpp"])), cpp_rust(), "evidence languages [\"cpp\"] disagree with the required [\"cpp\",\"rust\"]"),
        ("no languages", edited(|ev| ev["languages"] = json!(null)), cpp_rust(), "evidence languages null disagree with the required [\"cpp\",\"rust\"]"),
        (
            "manifest with other languages",
            good_evidence(),
            manifest_for("//tools/testing/hermetic:cpp_rust", &[]),
            "evidence languages [\"cpp\",\"rust\"] disagree with the required []",
        ),
        ("no artifacts", edited(|ev| ev["artifacts"] = json!([])), cpp_rust(), "evidence names no built artifacts"),
        (
            "artifact without a sha256",
            edited(|ev| ev["artifacts"][0]["sha256"] = json!("abc")),
            cpp_rust(),
            "artifact \"bazel-out/k8-fastbuild/bin/app\" has no sha256",
        ),
        (
            "target machines that disagree",
            edited(|ev| ev["target"]["machines"] = json!(["aarch64"])),
            cpp_rust(),
            "evidence target machines disagree with its artifacts",
        ),
        ("no native machine", edited(without_machine), cpp_rust(), "evidence names no native artifact machine"),
        (
            "c without a native machine",
            {
                let mut evidence = c_fixture_evidence();
                without_machine(&mut evidence);
                evidence
            },
            c_fixture(),
            "evidence names no native artifact machine",
        ),
        (
            "appimage without a native machine",
            appimage_evidence(),
            manifest_for("//tools/testing/hermetic:appimage", &["appimage"]),
            "evidence names no native artifact machine",
        ),
        (
            "artifact built by another compiler",
            compiled_by(json!(["clang version 23.1.2"])),
            compiler_manifest(),
            "artifact \"bazel-out/k8-fastbuild/bin/app\" was not built by gcc (\"GCC: (GNU) 16.2.0\"); its producers are [\"clang version 23.1.2\"]",
        ),
        ("artifact with no producer", compiled_by(json!([])), compiler_manifest(), "no artifact names its producer, so gcc (\"GCC: (GNU) 16.2.0\") is unproven"),
        (
            "macos markers on a linux exec",
            {
                let mut evidence = macos_evidence();
                evidence["exec"]["os"] = json!("linux");
                evidence
            },
            cpp_rust(),
            "required probe ambient_tool recorded expect \"fail\" marker \"Operation not permitted\", want expect \"fail\" marker \"dx-hermetic: undeclared ambient tool\"",
        ),
        (
            "fetch_fails with a download",
            {
                let (_, mut evidence) = fetch_fails_fixture();
                evidence["downloads"] = json!([["https://example.com/a.tar.xz", "00"]]);
                evidence
            },
            fetch_fails_fixture().0,
            "a consumer that fails at fetch downloaded [[\"https://example.com/a.tar.xz\",\"00\"]]",
        ),
    ]
    .into_iter()
    .map(|case| (case.0.to_owned(), case.1, case.2, case.3.to_owned()))
    .collect();
    for name in ["ambient_tool", "network", "home_config", "cache_miss"] {
        let marker = probe_expectation(name, Os::Linux).1;
        for (field, value, recorded) in [
            (
                "expect",
                json!("pass"),
                format!("expect \"pass\" marker \"{marker}\""),
            ),
            (
                "marker",
                json!(""),
                "expect \"fail\" marker \"\"".to_owned(),
            ),
        ] {
            cases.push((
                format!("{name} probe with {field} {value}"),
                with_probe(name, field, value),
                cpp_rust(),
                format!("required probe {name} recorded {recorded}, want expect \"fail\" marker \"{marker}\""),
            ));
        }
    }
    for name in REQUIRED_PROBES {
        cases.push((
            format!("no {name} probe"),
            edited(|ev| {
                ev["probes"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|probe| probe["name"] != *name);
            }),
            cpp_rust(),
            format!("evidence is missing required probe {name}"),
        ));
    }
    cases.push((
        "home_config_control probe with expect fail".to_owned(),
        with_probe("home_config_control", "expect", json!("fail")),
        cpp_rust(),
        "required probe home_config_control recorded expect \"fail\" marker \"\", want expect \"pass\" marker \"\""
            .to_owned(),
    ));
    let actual: Vec<(&str, String)> = cases
        .iter()
        .map(|case| {
            let error = verify_evidence(&case.1, "abc123", &case.2).expect_err(&case.0);
            (case.0.as_str(), error)
        })
        .collect();
    let expected: Vec<(&str, String)> = cases
        .iter()
        .map(|case| (case.0.as_str(), case.3.clone()))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn macos_evidence_is_checked_against_macos_markers() {
    verify_evidence(&macos_evidence(), "abc123", &cpp_rust()).unwrap();
}
