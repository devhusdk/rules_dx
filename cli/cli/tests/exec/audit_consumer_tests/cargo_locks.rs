use super::{
    NO_ADVISORIES, assert_unassessed, clean_runner, consumer_harness, error_event, findings,
    manifest_of, package_licenses, results_complete, run_with, uv_module,
};
use crate::audit_live_tests::{AuditRunner, seed_yanked, write_advisory};
use crate::test_support::{
    Harness, LAST_EVENT, UV_LOCK, encode_bep, json_events, write_bep_artifact,
};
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
const ANYIO_ADVISORY: &str = r#"[{
        "id": "PYSEC-2026-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "PyPI", "name": "anyio"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "4.1.0"}]}]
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
    let lock = format!("apps/rs/{}", Ecosystem::Cargo.lockfile());
    let unowned = Ecosystem::Cargo.lockfile();
    let mut found = findings(&out);
    found.sort_unstable();
    assert_eq!(
        found,
        [
            ("vuln/RUSTSEC-2021-0003".to_owned(), lock),
            ("vuln/unowned-lock".to_owned(), unowned.to_owned()),
        ],
        "{out}"
    );
    harness.write_source(
        "security.toml",
        "[[exception]]\nadvisory = \"RUSTSEC-2021-0003\"\n\
         package = \"smallvec\"\nset = \"crates\"\nversions = \">=1.6.0\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let spec = format!("uncovered:{unowned}");
    let accept = [
        "security",
        "--output=json",
        "crates",
        "--accept",
        &spec,
        "--reason",
        "reviewed",
        "--expires",
        "2999-01-01",
    ];
    let (accepted, accepted_out, accepted_err) = run_with(&accept, &runner, &harness);
    assert_eq!(accepted, 0i32, "{accepted_out}{accepted_err}");
    let (code_10, out_10, err_8) =
        run_with(&["security", "--output=json", "crates"], &runner, &harness);
    assert_eq!(code_10, 0i32, "{out_10}{err_8}");
    assert_eq!(findings(&out_10), [], "{out_10}");
}

#[test]
fn consumer_audit_reports_a_broken_cargo_manifest_and_checks_every_lock() {
    let harness = cargo_harness("cargo-broken-manifest");
    harness.write_source(
        "MODULE.bazel",
        &format!("{}{}", cargo_module(), uv_module()),
    );
    for dir in ["apps/frontend", "services/worker"] {
        harness.write_source(&format!("{dir}/{}", Ecosystem::Uv.lockfile()), UV_LOCK);
    }
    let manifest = format!("apps/rs/{}", manifest_of(Ecosystem::Cargo));
    harness.write_source(&manifest, "[workspace\n");
    write_advisory(&harness, "cargo", SMALLVEC_ADVISORY);
    write_advisory(&harness, "pypi", ANYIO_ADVISORY);
    let runner = clean_runner();
    let assert_reported = |code: i32, out: &str, err: &str| {
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(error_event(out).1.contains(&manifest), "{out}");
        assert!(!results_complete(out), "{out}");
    };
    let (code, out, err) = run_with(&["security", "--output=json"], &runner, &harness);
    assert_reported(code, &out, &err);
    let mut found: Vec<String> = findings(&out).into_iter().map(|(rule, _)| rule).collect();
    found.sort();
    found.dedup();
    assert_eq!(
        found,
        ["vuln/PYSEC-2026-0001", "vuln/RUSTSEC-2021-0003"],
        "{out}"
    );
    let (license_code, licenses, license_err) =
        run_with(&["license", "--output=json"], &runner, &harness);
    assert_reported(license_code, &licenses, &license_err);
    let packages: Vec<String> = package_licenses(&licenses)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(packages, ["smallvec", "anyio"], "{licenses}");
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
        assert_unassessed(&out, "crates", "cargo", extra.is_some());
    }
}

#[test]
fn consumer_cargo_license_comes_from_the_inventory() {
    let harness = cargo_harness("cargo-license");
    let runner = clean_runner();
    let (_, unknown, _) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
    assert_eq!(
        package_licenses(&unknown),
        [("smallvec".to_owned(), "UNKNOWN".to_owned())],
        "{unknown}"
    );
    harness.write_source(
        "license.toml",
        "[[inventory]]\npackage = \"smallvec\"\nfamily = \"cargo\"\nlicense = \"MIT OR Apache-2.0\"\nversions = \"1.6.0\"\n",
    );
    let (_, out, err) = run_with(&["license", "--output=json", "crates"], &runner, &harness);
    assert_eq!(
        package_licenses(&out),
        [("smallvec".to_owned(), "MIT OR Apache-2.0".to_owned())],
        "{out}{err}"
    );
    assert!(results_complete(&out), "{out}");
}

#[test]
fn consumer_cargo_license_of_an_outside_path_crate_comes_from_its_manifest() {
    let harness = consumer_harness(
        "cargo-path-license",
        "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n\
         crate.from_cargo(name = \"one\", cargo_lock = \"//one:Cargo.lock\", cargo_toml = \"//one:Cargo.toml\")\n\
         crate.from_cargo(name = \"two\", cargo_lock = \"//two:Cargo.lock\", cargo_toml = \"//two:Cargo.toml\")\n\
         use_repo(crate, \"one\", \"two\")\n",
        false,
    );
    for (set, license) in [("one", "MIT"), ("two", "GPL-3.0-only")] {
        let outside = harness.temp.join("vendor").join(set);
        fs::create_dir_all(&outside).expect("outside crate");
        fs::write(
            outside.join("Cargo.toml"),
            format!("[package]\nname = \"own\"\nversion = \"1.0.0\"\nlicense = \"{license}\"\n"),
        )
        .expect("outside manifest");
        harness.write_source(
            &format!("{set}/Cargo.toml"),
            &format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nown = {{ path = \"{}\" }}\n",
                outside.display()
            ),
        );
        harness.write_source(
            &format!("{set}/Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\"own\"]\n\n[[package]]\nname = \"own\"\nversion = \"1.0.0\"\n",
        );
    }
    harness.write_source("license.toml", "[distribution]\ninternal = [\"//...\"]\n");
    let runner = clean_runner();
    let (internal, internal_out, internal_err) =
        run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(internal, 0i32, "{internal_out}{internal_err}");
    harness.write_source("license.toml", "");
    let (code, out, err) = run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    let mut found: Vec<(String, String)> = findings(&out)
        .into_iter()
        .map(|(rule, _)| rule)
        .zip(
            package_licenses(&out)
                .into_iter()
                .map(|(_, license)| license),
        )
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("license/GPL-3.0-only", "GPL-3.0-only"),
            ("license/missing-notice-text", "MIT"),
        ]
        .map(|(rule, license)| (rule.to_owned(), license.to_owned())),
        "{out}{err}"
    );
    assert!(results_complete(&out), "{out}");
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
    assert_eq!(
        package_licenses(&out),
        [("smallvec".to_owned(), "MIT OR Apache-2.0".to_owned())],
        "{out}{err}"
    );
    assert!(results_complete(&out), "{out}");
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
    assert_eq!(
        package_licenses(&out),
        [("smallvec".to_owned(), "MIT OR Apache-2.0".to_owned())],
        "{out}{err}"
    );
    assert!(results_complete(&out), "{out}");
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

#[test]
fn an_audit_error_event_names_the_broken_file_and_its_line() {
    let lock = format!("apps/rs/{}", Ecosystem::Cargo.lockfile());
    let expired = "\n[[exception]]\nadvisory = \"RUSTSEC-2021-0003\"\npackage = \"smallvec\"\nset = \"crates\"\nversions = \">=1.6.0\"\nreason = \"reviewed\"\nexpires = \"2000-01-01\"\n";
    for (command, file, text, line) in [
        ("security", lock.as_str(), "not a lock\n", None),
        ("license", lock.as_str(), "not a lock\n", None),
        (
            "security",
            "security.toml",
            "\nextends = \"base.toml\"\n",
            Some(2u64),
        ),
        ("security", "security.toml", expired, Some(2u64)),
        ("license", "license.toml", "\nbroken\n", Some(2u64)),
    ] {
        let harness = cargo_harness("broken-place");
        write_advisory(&harness, "cargo", NO_ADVISORIES);
        harness.write_source(file, text);
        let (code, out, err) = run_with(
            &[command, "--output=json", "crates"],
            &clean_runner(),
            &harness,
        );
        assert_eq!(code, 1i32, "{command} {file}: {out}{err}");
        let errors: Vec<serde_json::Value> = json_events(&out)
            .into_iter()
            .filter(|event| event["event"] == "error")
            .collect();
        assert_eq!(errors.len(), 1, "{command} {file}: {out}");
        assert_eq!(errors[0]["path"], file, "{command}: {out}");
        assert_eq!(errors[0]["line"].as_u64(), line, "{command} {file}: {out}");
    }
}
