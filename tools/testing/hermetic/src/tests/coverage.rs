use super::{cpp_rust, good_evidence, probe_manifest, probe_record, verify};
use crate::constants::{DX_PROBES, REQUIRED_PROBES};
use crate::evidence::{
    CoveredSource, check_coverage, coverage_sources, owned_prefixes, required_probes,
    verify_evidence,
};
use crate::manifest::{Manifest, failure_probe_name};
use dx_path::host::Os;
use serde_json::{Value, json};

const OWNED_LCOV: &str = "SF:app/lib/Lib.java\nDA:1,1\nDA:2,0\nend_of_record\nSF:bazel-out/k8-fastbuild/bin/app/lib/BuildInfo.java\nDA:3,0\nend_of_record\n";

#[test]
fn owned_prefixes_map_patterns_to_packages() {
    let patterns: Vec<String> = ["//a/b/...", "//a/c:t", "//d", "//...", "//:all"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(
        owned_prefixes(&patterns),
        vec!["a/b/", "a/c/", "d/", "", ""]
    );
}

#[test]
fn coverage_sources_count_found_and_hit_lines() {
    assert_eq!(
        coverage_sources(OWNED_LCOV).unwrap(),
        vec![
            CoveredSource {
                path: "app/lib/Lib.java".to_owned(),
                lines_found: 2,
                lines_hit: 1,
            },
            CoveredSource {
                path: "bazel-out/k8-fastbuild/bin/app/lib/BuildInfo.java".to_owned(),
                lines_found: 1,
                lines_hit: 0,
            },
        ]
    );
    let _error8 = coverage_sources("DA:1,1\n").expect_err("expected an error");
}

#[test]
fn coverage_accepts_owned_sources_and_generated_files() {
    let manifest = probe_manifest();
    check_coverage(&coverage_sources(OWNED_LCOV).unwrap(), &manifest).unwrap();
}

#[test]
fn coverage_rejects_foreign_missing_or_unhit_sources() {
    let manifest = probe_manifest();
    let check = |extra: &str| {
        check_coverage(
            &coverage_sources(&format!("{OWNED_LCOV}{extra}")).unwrap(),
            &manifest,
        )
        .unwrap_err()
    };
    assert!(check("SF:app/lib/gson.jar\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:app/lib/Lib.class\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:external/gson/Gson.java\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:/abs/Lib.java\nDA:1,1\nend_of_record\n").contains("non-source"));
    assert!(check("SF:other/Lib.java\nDA:1,1\nend_of_record\n").contains("outside"));
    let unhit = "SF:app/lib/Lib.java\nDA:1,0\nend_of_record\n";
    let unhit_err = check_coverage(&coverage_sources(unhit).unwrap(), &manifest).unwrap_err();
    assert!(
        unhit_err.contains("no hit lines in app/lib/Lib.java"),
        "{unhit_err}"
    );
    let other = "SF:app/lib/Other.java\nDA:1,1\nend_of_record\n";
    let other_err = check_coverage(&coverage_sources(other).unwrap(), &manifest).unwrap_err();
    assert!(other_err.contains("misses app/lib/Lib.java"), "{other_err}");
    let empty_err = check_coverage(&[], &manifest).unwrap_err();
    assert!(empty_err.contains("no source files"), "{empty_err}");
}

fn probe_evidence(manifest: &Manifest) -> Value {
    let mut evidence = good_evidence();
    evidence["qualification"] = json!(manifest.label);
    evidence["languages"] = json!(manifest.languages);
    let probes = evidence["probes"].as_array_mut().unwrap();
    probes.push(probe_record("fetch_coverage", "pass", "", "allowed", &[]));
    probes.push(probe_record("coverage", "pass", "", "denied", &[]));
    for name in DX_PROBES {
        probes.push(probe_record(name, "pass", "", "denied", &[]));
    }
    for entry in &manifest.failures {
        let (label, marker) = (&entry.0, &entry.1);
        probes.push(probe_record(
            &failure_probe_name(label),
            "fail",
            marker,
            "denied",
            &["build", "--", label],
        ));
    }
    evidence["coverage"] = json!({
        "report": "coverage.lcov",
        "sources": [{"path": "app/lib/Lib.java", "lines_found": 2u64, "lines_hit": 1u64}],
    });
    evidence
}

fn without_probe(evidence: &Value, name: &str) -> Value {
    let mut out = evidence.clone();
    out["probes"]
        .as_array_mut()
        .unwrap()
        .retain(|probe| probe["name"] != name);
    out
}

fn probe_mut<'a>(evidence: &'a mut Value, name: &str) -> &'a mut Value {
    evidence["probes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|probe| probe["name"] == name)
        .unwrap()
}

#[test]
fn verify_accepts_complete_failure_and_coverage_evidence() {
    let manifest = probe_manifest();
    verify_evidence(&probe_evidence(&manifest), "abc123", &manifest).unwrap();
}

#[test]
fn verify_requires_every_failure_probe() {
    let manifest = probe_manifest();
    let evidence = probe_evidence(&manifest);
    let name = "fails___app_cli_cli_indirect";
    let err = verify_evidence(&without_probe(&evidence, name), "abc123", &manifest).unwrap_err();
    assert!(
        err.contains(&format!("missing required probe {name}")),
        "{err}"
    );
    let mut wrong = evidence.clone();
    probe_mut(&mut wrong, name)["marker"] = json!("cannot find symbol");
    let wrong_err = verify_evidence(&wrong, "abc123", &manifest).unwrap_err();
    assert!(wrong_err.contains("recorded expect"), "{wrong_err}");
    let mut online = evidence.clone();
    probe_mut(&mut online, name)["network"] = json!("allowed");
    let online_err = verify_evidence(&online, "abc123", &manifest).unwrap_err();
    assert!(online_err.contains("ran with network"), "{online_err}");
    let mut elsewhere = evidence;
    probe_mut(&mut elsewhere, name)["argv"] = json!(["build", "--", "//app:other"]);
    let elsewhere_err = verify_evidence(&elsewhere, "abc123", &manifest).unwrap_err();
    assert!(
        elsewhere_err.contains("did not build //app/cli:cli_indirect"),
        "{elsewhere_err}"
    );
}

#[test]
fn verify_requires_coverage_probes_and_owned_sources() {
    let manifest = probe_manifest();
    let evidence = probe_evidence(&manifest);
    for name in [
        "coverage",
        "fetch_coverage",
        "dx_generate_check",
        "dx_coverage",
    ] {
        let err =
            verify_evidence(&without_probe(&evidence, name), "abc123", &manifest).unwrap_err();
        assert!(
            err.contains(&format!("missing required probe {name}")),
            "{err}"
        );
    }
    let mut online = evidence.clone();
    probe_mut(&mut online, "dx_coverage")["network"] = json!("allowed");
    let online_err = verify_evidence(&online, "abc123", &manifest).unwrap_err();
    assert!(online_err.contains("ran with network"), "{online_err}");
    let mut jar = evidence.clone();
    jar["coverage"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path": "app/lib/gson.jar", "lines_found": 1u64, "lines_hit": 1u64}));
    let jar_err = verify_evidence(&jar, "abc123", &manifest).unwrap_err();
    assert!(
        jar_err.contains("non-source file app/lib/gson.jar"),
        "{jar_err}"
    );
    let mut unrecorded = evidence;
    unrecorded["coverage"] = json!(null);
    let unrecorded_err = verify_evidence(&unrecorded, "abc123", &manifest).unwrap_err();
    assert!(
        unrecorded_err.contains("no coverage sources"),
        "{unrecorded_err}"
    );
}

#[test]
fn verify_keeps_the_base_probe_set_without_failures_or_coverage() {
    let manifest = cpp_rust();
    assert!(manifest.failures.is_empty() && manifest.coverage.is_empty());
    let names: Vec<String> = required_probes(&manifest, Os::Linux)
        .into_iter()
        .map(|(name, ..)| name)
        .collect();
    assert_eq!(
        names,
        REQUIRED_PROBES
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    );
    verify(&good_evidence()).unwrap();
}

#[test]
fn coverage_exclusions_close_in_the_module_that_opens_them() {
    for (path, source) in [
        ("lib.rs", include_str!("../lib.rs")),
        ("qualify.rs", include_str!("../qualify.rs")),
        ("session.rs", include_str!("../session.rs")),
    ] {
        if let Err(error) = dx_lcov::find_ignores(path, source) {
            panic!("{path}: {error}");
        }
    }
}
