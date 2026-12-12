use super::{NO_ADVISORIES, clean_runner, consumer_harness, manifest_of, run_with};
use crate::audit_live_tests::{AuditRunner, seed_yanked, write_advisory};
use crate::test_support::{Harness, LAST_EVENT, encode_bep, write_bep_artifact};
use dx_adopt::dependency_sets::Ecosystem;
use std::fs;

const SMALLVEC_LOCK: &str = "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\"smallvec\"]\n\n[[package]]\nname = \"smallvec\"\nversion = \"1.6.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"fe0f37c9e8f3c5a4a66ad655a93c74daac4ad00c441533bf5c6e7990bb42604e\"\n";
const SMALLVEC_ADVISORY: &str = r#"[{
        "id": "RUSTSEC-2021-0003",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "crates.io", "name": "smallvec"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "1.6.0"}, {"fixed": "1.6.1"}]}]
        }]
    }]"#;

fn cargo_module() -> String {
    let v0 = Ecosystem::Cargo.lockfile();
    let v1 = manifest_of(Ecosystem::Cargo);
    format!(
        "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//apps/rs:{v0}\", cargo_toml = \"//apps/rs:{v1}\")\nuse_repo(crate, \"crates\")\n"
    )
}

fn cargo_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &cargo_module(), false);
    harness.write_source(
        &format!("apps/rs/{}", manifest_of(Ecosystem::Cargo)),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
    );
    harness.write_source(
        &format!("apps/rs/{}", Ecosystem::Cargo.lockfile()),
        SMALLVEC_LOCK,
    );
    seed_yanked(&harness, "cargo", &["smallvec"]);
    harness
}

#[test]
fn consumer_cargo_set_reads_only_its_cargo_lock_and_the_cargo_snapshot() {
    let harness = cargo_harness("cargo-vuln");
    harness.write_source(Ecosystem::Cargo.lockfile(), "not a lock\n");
    write_advisory(&harness, "cargo", SMALLVEC_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "crates"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(out.contains("vuln/RUSTSEC-2021-0003"), "{out}");
    assert!(
        out.contains(&format!("apps/rs/{}", Ecosystem::Cargo.lockfile())),
        "{out}"
    );
    assert!(!out.contains("pypi"), "{out}");
    harness.write_source(
        "security.toml",
        "schema_version = 1\n[[exception]]\nadvisory = \"RUSTSEC-2021-0003\"\n\
         package = \"smallvec\"\nset = \"crates\"\nversions = \">=1.6.0\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let (code_10, out_10, err_8) =
        run_with(&["security", "--output=json", "crates"], &runner, &harness);
    assert_eq!(code_10, 0i32, "{out_10}{err_8}");
    assert!(!out_10.contains("vuln/RUSTSEC"), "{out_10}");
}

#[test]
fn consumer_cargo_missing_snapshot_fails_and_is_never_clean() {
    for extra in [None, Some("--offline")] {
        let harness = cargo_harness("cargo-missing");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let runner = clean_runner();
        let mut argv = vec!["security", "--output=json"];
        argv.extend(extra);
        argv.push("crates");
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_ne!(code, 0i32, "{extra:?} {out}{err}");
        assert!(out.contains("failed to assess crates"), "{out}{err}");
        assert!(out.contains("cargo advisories"), "{out}{err}");
        assert!(!out.contains("no advisory coverage"), "{out}");
        assert!(!out.contains("audit_security_clean"), "{out}");
        if extra.is_some() {
            assert!(out.contains("offline_required"), "{out}{err}");
        }
    }
}

#[test]
fn consumer_cargo_license_comes_from_the_inventory() {
    let harness = cargo_harness("cargo-license");
    let runner = clean_runner();
    let (_, unknown, _) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
    assert!(unknown.contains("UNKNOWN"), "{unknown}");
    harness.write_source(
        "license.toml",
        "schema_version = 1\n[[inventory]]\npackage = \"smallvec\"\nset = \"cargo\"\nlicense = \"MIT OR Apache-2.0\"\nversions = \"1.6.0\"\n",
    );
    let (_, out, err) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
    assert!(out.contains("smallvec"), "{out}{err}");
    assert!(out.contains("MIT OR Apache-2.0"), "{out}{err}");
    assert!(!out.contains("UNKNOWN"), "{out}");
    assert!(!out.contains("failed to assess"), "{out}");
}

#[test]
fn consumer_cargo_license_comes_from_the_cached_crate_manifest() {
    let harness = cargo_harness("cargo-cached-license");
    let checksum = "fe0f37c9e8f3c5a4a66ad655a93c74daac4ad00c441533bf5c6e7990bb42604e";
    let mut tar = dx_archive::TarWriter::new();
    tar.add_file(
        "smallvec-1.6.0/Cargo.toml",
        b"[package]\nname = \"smallvec\"\nversion = \"1.6.0\"\nlicense = \"MIT OR Apache-2.0\"\n",
        0o644,
    )
    .expect("manifest");
    let cache = harness.workspace.join("repo_cache");
    let entry = cache.join("content_addressable/sha256").join(checksum);
    fs::create_dir_all(&entry).expect("cache entry");
    fs::write(entry.join("file"), tar.finish().expect("archive")).expect("crate");
    harness.write_source(
        ".bazelrc",
        &format!("common --repository_cache={}\n", cache.display()),
    );
    let runner = clean_runner();
    let (_, out, err) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
    assert!(out.contains("MIT OR Apache-2.0"), "{out}{err}");
    assert!(!out.contains("UNKNOWN"), "{out}");
}

#[test]
fn consumer_cargo_license_is_built_through_bazel_without_a_cached_crate() {
    let harness = cargo_harness("cargo-built-license");
    let env = write_bep_artifact(
        &harness,
        "cargo_toml_env_vars.env",
        b"CARGO_PKG_NAME=smallvec\nCARGO_PKG_VERSION=1.6.0\nCARGO_PKG_LICENSE=MIT OR Apache-2.0\n",
    );
    let events = [
        serde_json::json!({"id": {"namedSet": {"id": "env"}}, "namedSetOfFiles": {"files": [{"name": "cargo_toml_env_vars.env", "uri": env}]}}),
        serde_json::json!({
            "id": {"targetCompleted": {"label": "@crates//smallvec-1.6.0:smallvec-1.6.0"}},
            "completed": {"success": true, "outputGroup": [
                {"name": "dx_crate_licenses", "fileSets": [{"id": "env"}]},
            ]},
        }),
    ]
    .map(|event| event.to_string());
    let runner = AuditRunner {
        bep: Some(
            encode_bep(&[events.join("\n"), LAST_EVENT.to_owned()].join("\n"))
                .expect("build events"),
        ),
        ..clean_runner()
    };
    let (_, out, err) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
    assert!(out.contains("MIT OR Apache-2.0"), "{out}{err}");
    assert!(!out.contains("UNKNOWN"), "{out}");
    assert!(!out.contains("failed to read crate licenses"), "{out}");
    let builds = runner.calls.borrow();
    let build = builds
        .iter()
        .find(|argv| argv.iter().any(|arg| arg.starts_with("--aspects=")))
        .expect("crate license build");
    assert!(
        build.contains(&"@crates//smallvec-1.6.0".to_owned()),
        "{build:?}"
    );
}
