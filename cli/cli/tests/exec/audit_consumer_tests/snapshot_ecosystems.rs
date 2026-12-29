use super::{
    MANIFEST, MANIFEST_DIGEST, NO_ADVISORIES, assert_unassessed, clean_runner, consumer_harness,
    error_event, findings, manifest_of, named, results_complete, run_online, run_with,
};
use crate::audit_live_tests::{stand_go_builds, write_advisory, write_cached};
use crate::test_support::Harness;
use dx_adopt::dependency_sets::Ecosystem;
use dx_audit::advisory_fetch;
use dx_audit::exception::ExceptionProblem;
use dx_error::code::ErrorCode;
use dx_lock::INPUTS_MARKER;
use std::fs;
use std::path::Path;

const PUB_ADVISORY: &str = r#"[{
        "id": "GHSA-pub-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Pub", "name": "http"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "0.13.3"}]}]
        }]
    }]"#;
const SWIFT_MODULE: &str = "swiftpm = use_extension(\"@rules_dx//swift:extensions.bzl\", \"swiftpm\")\nswiftpm.lock(name = \"swiftpm\", lock = \"//apps/swift:deps.lock.json\")\n";
const SWIFT_ADVISORY: &str = r#"[{
        "id": "GHSA-swift-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "SwiftURL", "name": "github.com/apple/swift-argument-parser"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.8.3"}]}]
        }]
    }]"#;
const UBUNTU_ADVISORY: &str = r#"[{
        "fixed": ["2.35-0ubuntu3.8"],
        "id": "USN-1-1",
        "package": "libc6",
        "set": "apt",
        "severity": "high",
        "versions": "<2.35-0ubuntu3.8"
    }]"#;
const HEX_ADVISORY: &str = r#"[{
        "id": "GHSA-hex-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Hex", "name": "plug"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.15.1"}]}]
        }]
    }]"#;
const MAVEN_ADVISORY: &str = r#"[{
        "id": "GHSA-maven-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Maven", "name": "com.example:lib"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "1.0"}, {"fixed": "1.2"}]}]
        }]
    }]"#;
const NUGET_ADVISORY: &str = r#"[{
        "id": "GHSA-nuget-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "NuGet", "name": "Example.Lib"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "1.0"}, {"fixed": "1.2"}]}]
        }]
    }]"#;
const GO_ADVISORY: &str = r#"[{
        "id": "GHSA-go-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Go", "name": "github.com/example/lib"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.2.0"}]}]
        }]
    }]"#;
const CPANSA: &str = "{\"Mojolicious\":{\"distribution\":\"Mojolicious\",\"advisories\":[{\"id\":\"CPANSA-Mojolicious-2018-03\",\"affected_versions\":[\">=7.0,<7.58\"],\"fixed_versions\":[\">=7.58\"],\"severity\":\"high\"}]}}";
const HACKAGE_ADVISORY: &str = r#"[{
        "id": "HSEC-2026-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "Hackage", "name": "safe"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "0.3.22"}]}]
        }]
    }]"#;

fn pub_module() -> String {
    let v0 = Ecosystem::Pub.lockfile();
    format!(
        "pub = use_extension(\"@rules_dart//dart/pub:extensions.bzl\", \"pub\")\npub.from_lock(name = \"dart_deps\", lock = \"//apps/dart:{v0}\")\n"
    )
}

fn pub_harness(name: &str, version: &str) -> Harness {
    let harness = consumer_harness(name, &pub_module(), false);
    harness.write_source(
        &format!("apps/dart/{}", manifest_of(Ecosystem::Pub)),
        "name: app\ndependencies:\n  http: ^0.13.0\n",
    );
    let digest = harness
        .lock_inputs(Path::new("apps/dart"), "pub")
        .into_values()
        .next()
        .expect("pubspec digest");
    harness.write_source(
        &format!("apps/dart/{}", Ecosystem::Pub.lockfile()),
        &format!(
            "{INPUTS_MARKER}{digest}\npackages:\n  http:\n    dependency: \"direct main\"\n    description:\n      name: http\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"{version}\"\n"
        ),
    );
    harness
}

#[test]
fn a_pubspec_lock_that_dx_never_wrote_is_still_assessed() {
    let harness = pub_harness("pub-unmarked", "0.13.2");
    let lock = format!("apps/dart/{}", Ecosystem::Pub.lockfile());
    let path = harness.workspace.join(&lock);
    let text = fs::read_to_string(path).expect("lock");
    let unmarked: String = text
        .split_inclusive('\n')
        .filter(|line| !line.starts_with(INPUTS_MARKER))
        .collect();
    harness.write_source(&lock, &unmarked);
    write_advisory(&harness, "pub", PUB_ADVISORY);
    let (code, out, err) = run_with(
        &["security", "--output=json", "dart_deps"],
        &clean_runner(),
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(!out.contains("is stale"), "{out}");
    assert!(out.contains("vuln/GHSA-pub-0001"), "{out}");
}

#[test]
fn consumer_pub_set_reports_a_vulnerable_lock_and_passes_the_fixed_one() {
    let harness = pub_harness("pub-vuln", "0.13.2");
    write_advisory(&harness, "pub", PUB_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "dart_deps"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-pub-0001".to_owned(),
            format!("apps/dart/{}", Ecosystem::Pub.lockfile())
        )],
        "{out}"
    );
    let fixed = pub_harness("pub-fixed", "0.13.3");
    write_advisory(&fixed, "pub", PUB_ADVISORY);
    let (code_9, out_9, err_7) =
        run_with(&["security", "--output=json", "dart_deps"], &runner, &fixed);
    assert_eq!(code_9, 0i32, "{out_9}{err_7}");
    assert_eq!(findings(&out_9), [], "{out_9}");
}

fn swift_harness(name: &str, version: &str) -> Harness {
    let harness = consumer_harness(name, SWIFT_MODULE, false);
    harness.write_source(
        &format!("apps/swift/{}", manifest_of(Ecosystem::SwiftPm)),
        "// swift-tools-version: 6.0\nimport PackageDescription\nlet package = Package(name: \"app\", dependencies: [.package(url: \"https://github.com/apple/swift-argument-parser\", exact: \"1.8.2\")], targets: [])\n",
    );
    harness.write_source(
        &format!("apps/swift/{}", Ecosystem::SwiftPm.lockfile()),
        &format!(
            "{{\"pins\":[{{\"identity\":\"swift-argument-parser\",\"kind\":\"remoteSourceControl\",\"location\":\"https://github.com/apple/swift-argument-parser\",\"state\":{{\"revision\":\"abc\",\"version\":\"{version}\"}}}}],\"version\":3}}"
        ),
    );
    harness.write_dx_lock(
        "apps/swift/deps.lock.json",
        "swiftpm",
        &serde_json::json!([]),
    );
    harness
}

fn hex_module() -> String {
    let v0 = Ecosystem::Hex.lockfile();
    format!(
        "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//third_party/elixir:{v0}\")\n"
    )
}

fn hex_harness(name: &str, version: &str) -> Harness {
    let harness = consumer_harness(name, &hex_module(), false);
    harness.write_source(
        &format!("third_party/elixir/{}", manifest_of(Ecosystem::Hex)),
        "defmodule App do\nend\n",
    );
    harness.write_dx_lock(
        &format!("third_party/elixir/{}", Ecosystem::Hex.lockfile()),
        "hex",
        &serde_json::json!([{
            "name": "plug",
            "version": version,
            "archives": [{
                "urls": [format!("https://repo.hex.pm/tarballs/plug-{version}.tar")],
                "sha256": MANIFEST_DIGEST,
            }],
        }]),
    );
    harness
}

#[test]
fn consumer_swiftpm_set_reports_a_vulnerable_pin_and_passes_the_fixed_one() {
    let harness = swift_harness("swift-vuln", "1.8.2");
    write_advisory(&harness, "swifturl", SWIFT_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "swiftpm"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-swift-0001".to_owned(),
            format!("apps/swift/{}", Ecosystem::SwiftPm.lockfile())
        )],
        "{out}"
    );
    let fixed = swift_harness("swift-fixed", "1.8.3");
    write_advisory(&fixed, "swifturl", SWIFT_ADVISORY);
    let (code_8, out_8, err_6) =
        run_with(&["security", "--output=json", "swiftpm"], &runner, &fixed);
    assert_eq!(code_8, 0i32, "{out_8}{err_6}");
    assert_eq!(findings(&out_8), [], "{out_8}");
}

#[test]
fn a_terraform_provider_is_checked_against_the_advisories_of_its_go_module() {
    let advisory = GO_ADVISORY.replace(
        "github.com/example/lib",
        "github.com/hashicorp/terraform-provider-vault",
    );
    let provider = "registry.terraform.io/hashicorp/vault";
    let exception = format!(
        "[[exception]]\nadvisory = \"GHSA-go-0001\"\npackage = \"{provider}\"\nset = \"providers\"\nversions = \"<1.2.0\"\nreason = \"reviewed\"\nexpires = \"2999-01-01\"\n"
    );
    for (name, version, accepted, want) in [
        ("terraform-vuln", "1.1.0", "", 1i32),
        ("terraform-accepted", "1.1.0", exception.as_str(), 0i32),
        ("terraform-fixed", "1.2.0", "", 0i32),
    ] {
        let harness = consumer_harness(
            name,
            "terraform = use_extension(\"@rules_dx//terraform:extensions.bzl\", \"terraform\")\nterraform.lock(name = \"providers\", lock = \"//infra:terraform.lock.json\")\n",
            false,
        );
        harness.write_source("infra/main.tf", MANIFEST);
        harness.write_source("infra/.terraform.lock.hcl", "");
        harness.write_dx_lock(
            "infra/terraform.lock.json",
            "terraform",
            &serde_json::json!([{
                "name": provider,
                "version": version,
                "archives": [{"urls": ["https://example.com/a.zip"], "sha256": MANIFEST_DIGEST}],
            }]),
        );
        harness.write_source("security.toml", accepted);
        write_advisory(&harness, "go", &advisory);
        let (code, out, err) = run_with(
            &["security", "--output=json", "providers"],
            &clean_runner(),
            &harness,
        );
        assert_eq!(code, want, "{name}: {out}{err}");
        assert!(!out.contains("not checked"), "{name}: {out}");
        let found = findings(&out);
        if want == 0i32 {
            assert_eq!(found, [], "{name}: {out}");
        } else {
            let lock = "infra/terraform.lock.json".to_owned();
            assert_eq!(found, [("vuln/GHSA-go-0001".to_owned(), lock)], "{name}");
        }
    }
}

#[test]
fn an_apt_lock_is_checked_against_the_notices_of_its_ubuntu_release() {
    let lock = |suite: &str, version: &str| {
        serde_json::json!({
            "input_data": {"sources": [{"components": ["main"], "suites": [suite]}]},
            "packages": [{"arch": "amd64", "name": "libc6", "version": version}],
            "version": 2
        })
        .to_string()
    };
    for (name, suite, version, found, code) in [
        ("apt-vuln", "jammy-security", "2.35-0ubuntu3", true, 1i32),
        ("apt-fixed", "jammy", "2.35-0ubuntu3.10", false, 0i32),
        ("apt-unknown", "no-such-suite", "2.35-0ubuntu3", false, 1i32),
    ] {
        let harness = consumer_harness(
            name,
            "apt = use_extension(\"@bazel_linux_packages//apt:extensions.bzl\", \"apt\")\napt.ubuntu(name = \"sysroot\", lockfile = \"//sys:ubuntu.lock.json\")\napt.ubuntu(name = \"other\", lockfile = \"//sys:other.lock.json\")\n",
            false,
        );
        harness.write_source("sys/ubuntu.lock.json", &lock(suite, version));
        harness.write_source("sys/other.lock.json", &lock("jammy", "2.35-0ubuntu3.10"));
        write_cached(&harness, "ubuntu-22.04", UBUNTU_ADVISORY);
        let (got, out, err) = run_with(
            &["security", "--output=json", "sysroot"],
            &clean_runner(),
            &harness,
        );
        assert_eq!(got, code, "{name}: {out}{err}");
        assert!(!out.contains("not checked"), "{name}: {out}");
        let notice = ("vuln/USN-1-1".to_owned(), "sys/ubuntu.lock.json".to_owned());
        assert_eq!(findings(&out).contains(&notice), found, "{name}: {out}");
    }
}

#[test]
fn consumer_hex_set_reports_a_vulnerable_lock_and_passes_the_fixed_one() {
    let harness = hex_harness("hex-vuln", "1.15.0");
    write_advisory(&harness, "hex", HEX_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "deps"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-hex-0001".to_owned(),
            format!("third_party/elixir/{}", Ecosystem::Hex.lockfile())
        )],
        "{out}"
    );
    let fixed = hex_harness("hex-fixed", "1.15.1");
    write_advisory(&fixed, "hex", HEX_ADVISORY);
    let (code_7, out_7, err_5) = run_with(&["security", "--output=json", "deps"], &runner, &fixed);
    assert_eq!(code_7, 0i32, "{out_7}{err_5}");
    assert_eq!(findings(&out_7), [], "{out_7}");
}

fn maven_module() -> String {
    let v0 = Ecosystem::Maven.lockfile();
    format!(
        "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.from_toml(libs_versions_toml = \"//third_party:gradle/libs.versions.toml\")\nmaven.install(lock_file = \"//third_party:{v0}\")\nuse_repo(maven, \"maven\")\n"
    )
}

fn maven_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &maven_module(), false);
    harness.write_source(
        &format!("third_party/{}", Ecosystem::Maven.lockfile()),
        "{\"__INPUT_ARTIFACTS_HASH\":1,\"__RESOLVED_ARTIFACTS_HASH\":2,\"artifacts\":{\"com.example:lib\":{\"shasums\":{\"jar\":\"x\"},\"version\":\"1.1\"}},\"repositories\":{\"https://repo1.maven.org/maven2/\":[\"com.example:lib\"]}}\n",
    );
    harness
}

#[test]
fn consumer_maven_set_reads_its_declared_lock_and_the_maven_snapshot() {
    let harness = maven_harness("maven-vuln");
    write_advisory(&harness, "maven", MAVEN_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "maven"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-maven-0001".to_owned(),
            format!("third_party/{}", Ecosystem::Maven.lockfile())
        )],
        "{out}"
    );
    harness.write_source(
        "security.toml",
        "[[exception]]\nadvisory = \"GHSA-maven-0001\"\n\
         package = \"com.example:lib\"\nset = \"maven\"\nversions = \"1.1\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let (code_6, out_6, err_4) =
        run_with(&["security", "--output=json", "maven"], &runner, &harness);
    assert_eq!(code_6, 0i32, "{out_6}{err_4}");
    assert_eq!(findings(&out_6), [], "{out_6}");
}

#[test]
fn consumer_maven_missing_snapshot_fails_and_is_never_clean() {
    for extra in [None, Some("--offline")] {
        let harness = maven_harness("maven-missing");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let runner = clean_runner();
        let mut argv = vec!["security", "--output=json"];
        argv.extend(extra);
        argv.push("maven");
        let (code, out, err) = run_online(&argv, &runner, &harness);
        assert_ne!(code, 0i32, "{extra:?} {out}{err}");
        assert_unassessed(&out, "maven", "maven", extra.is_some());
    }
}

fn nuget_module() -> String {
    format!(
        "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//dn:{}\")\n",
        Ecosystem::Nuget.lockfiles()[0]
    )
}

fn nuget_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &nuget_module(), false);
    harness.write_source(
        &format!("dn/{}", manifest_of(Ecosystem::Nuget)),
        "<Project><ItemGroup><PackageVersion Include=\"Example.Lib\" Version=\"1.1.0\" /></ItemGroup></Project>\n",
    );
    harness.write_dx_lock(
        &format!("dn/{}", Ecosystem::Nuget.lockfiles()[0]),
        "nuget",
        &serde_json::json!([{
            "name": "Example.Lib",
            "version": "1.1.0",
            "archives": [{
                "type": "zip",
                "urls": ["https://api.nuget.org/v3-flatcontainer/example.lib/1.1.0/example.lib.1.1.0.nupkg"],
                "sha256": MANIFEST_DIGEST,
            }],
        }]),
    );
    harness
}

#[test]
fn consumer_nuget_set_reads_its_lock_and_the_nuget_snapshot() {
    let harness = nuget_harness("nuget-vuln");
    write_advisory(&harness, "nuget", NUGET_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "nuget"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-nuget-0001".to_owned(),
            format!("dn/{}", Ecosystem::Nuget.lockfiles()[0])
        )],
        "{out}"
    );
}

#[test]
fn consumer_nuget_missing_snapshot_fails_and_is_never_clean() {
    let harness = nuget_harness("nuget-missing");
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let runner = clean_runner();
    let (code, out, err) = run_online(&["security", "--output=json", "nuget"], &runner, &harness);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_unassessed(&out, "nuget", "nuget", false);
}

fn go_module() -> String {
    let v0 = manifest_of(Ecosystem::Go);
    format!(
        "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//g:{v0}\")\nuse_repo(go_deps, \"com_github_example_lib\")\n"
    )
}

fn stand_go(harness: &Harness, builds: &[(&str, &str)]) {
    harness.query.stand_repo_mapping(&[(
        "com_github_example_lib",
        "gazelle++go_deps+com_github_example_lib",
    )]);
    stand_go_builds(harness, "gazelle++go_deps+", builds);
}

fn go_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &go_module(), false);
    stand_go(&harness, &[("github.com/example/lib", "v1.1.0")]);
    harness.write_source(
        &format!("g/{}", manifest_of(Ecosystem::Go)),
        "module example.com/m\n\ngo 1.22\n\nrequire github.com/example/lib v1.1.0\n",
    );
    harness.write_source(
        &format!("g/{}", Ecosystem::Go.lockfile()),
        "github.com/example/lib v1.1.0 h1:abc=\n",
    );
    harness
}

#[test]
fn consumer_go_set_reads_its_go_mod_and_the_go_snapshot() {
    let harness = go_harness("go-vuln");
    write_advisory(&harness, "go", GO_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "go"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/GHSA-go-0001".to_owned(),
            format!("g/{}", manifest_of(Ecosystem::Go))
        )],
        "{out}"
    );
    harness.write_source(
        "security.toml",
        "[[exception]]\nadvisory = \"GHSA-go-0001\"\n\
         package = \"github.com/example/lib\"\nset = \"go\"\nversions = \"1.1.0\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let (code_5, out_5, err_3) = run_with(&["security", "--output=json", "go"], &runner, &harness);
    assert_eq!(code_5, 0i32, "{out_5}{err_3}");
    assert_eq!(findings(&out_5), [], "{out_5}");
}

#[test]
fn a_go_set_is_checked_at_the_versions_that_bazel_builds() {
    let lib = "github.com/example/lib";
    let advisory = GO_ADVISORY
        .replace("\"introduced\": \"0\"", "\"introduced\": \"1.3.0\"")
        .replace("1.2.0", "1.5.0");
    let unhubbed = go_module().replace("use_repo(go_deps, \"com_github_example_lib\")\n", "");
    let raised = "github.com/example/lib@v1.4.0 vulnerable to GHSA-go-0001";
    let served = format!("Go modules that Bazel takes from a Bazel module: {lib} (set go)");
    let unnamed =
        "Go versions another module raises (MODULE.bazel has no use_repo for the set): go";
    let unread = "cannot tell which Go versions Bazel builds for go: query show_repo failed";
    for (case, module, builds, code, wanted) in [
        ("same", go_module(), vec![(lib, "v1.1.0")], 0, None),
        (
            "raised",
            go_module(),
            vec![(lib, "v1.4.0")],
            1,
            Some(raised),
        ),
        ("served", go_module(), vec![], 0, Some(served.as_str())),
        ("unhubbed", unhubbed, vec![], 0, Some(unnamed)),
        (
            "unread",
            go_module(),
            vec![(lib, "v1.1.0")],
            1,
            Some(unread),
        ),
    ] {
        let harness = go_harness(&format!("go-build-{case}"));
        harness.write_source("MODULE.bazel", &module);
        harness.query.repo_definitions.borrow_mut().clear();
        if case != "unread" {
            stand_go(&harness, &builds);
        }
        write_advisory(&harness, "go", &advisory);
        let (found, out, err) = run_with(&["security", "go"], &clean_runner(), &harness);
        assert_eq!(found, code, "{case}: {out}{err}");
        let shown = format!("{out}{err}");
        for text in [raised, &served, unnamed, unread] {
            assert_eq!(
                shown.contains(text),
                wanted == Some(text),
                "{case} {text}: {shown}"
            );
        }
    }
}

#[test]
fn a_go_module_that_the_project_marks_private_is_unassessed() {
    let env =
        |name: &str, value: &str| format!("go_deps.config(go_env = {{\"{name}\": \"{value}\"}})\n");
    let proxy = "https://go.example.com";
    let public = "https://proxy.golang.org";
    let git = Some(
        "the Git repository https://corp.example.com#94f8ea6c1819d9b8e32d8857ebf7a0de".to_owned(),
    );
    let private = Some(
        "the private registry https://go.example.com#f52a0413efc71199b8404b40ebb0c6d7".to_owned(),
    );
    let unnamed = Some("a registry that the lock file does not name".to_owned());
    for (case, config, bazelrc, source) in [
        ("public", String::new(), String::new(), None),
        (
            "other",
            env("GOPRIVATE", "example.org"),
            String::new(),
            None,
        ),
        (
            "private",
            env("GOPRIVATE", "example.org,corp.*.com"),
            String::new(),
            git.clone(),
        ),
        (
            "no-proxy",
            env("GONOPROXY", "corp.example.com/own/"),
            String::new(),
            git.clone(),
        ),
        (
            "no-sum",
            env("GONOSUMDB", "corp.example.com"),
            String::new(),
            git.clone(),
        ),
        (
            "proxy",
            env("GOPROXY", &format!("{proxy}/made-up,direct")),
            String::new(),
            private,
        ),
        (
            "public-proxy",
            env("GOPROXY", &format!("{public},direct")),
            String::new(),
            None,
        ),
        (
            "both-proxies",
            env("GOPROXY", &format!("{public}|{proxy}")),
            String::new(),
            Some(format!("the private registry {proxy}")),
        ),
        (
            "direct",
            env("GOPROXY", "direct"),
            String::new(),
            unnamed.clone(),
        ),
        (
            "no-sum-db",
            env("GOSUMDB", "off"),
            String::new(),
            unnamed.clone(),
        ),
        (
            "inherited",
            "go_deps.config(go_env_inherit = [\"GOPRIVATE\"])\n".to_owned(),
            String::new(),
            unnamed,
        ),
        (
            "bazelrc",
            String::new(),
            "common --repo_env=GOPRIVATE=corp.example.com\n".to_owned(),
            git,
        ),
    ] {
        let module = format!("{}{config}", go_module());
        let harness = consumer_harness(&format!("go-{case}"), &module, false);
        harness.write_source(
            &format!("g/{}", manifest_of(Ecosystem::Go)),
            "module example.com/m\n\ngo 1.22\n\nrequire corp.example.com/own v1.0.0\n",
        );
        harness.write_source(
            &format!("g/{}", Ecosystem::Go.lockfile()),
            "corp.example.com/own v1.0.0 h1:abc=\n",
        );
        stand_go(&harness, &[("corp.example.com/own", "v1.0.0")]);
        harness.write_source(".bazelrc", &bazelrc);
        write_advisory(&harness, "go", NO_ADVISORIES);
        let runner = clean_runner();
        let (code, out, err) = run_with(&["security", "--output=json", "go"], &runner, &harness);
        assert_eq!(code, i32::from(source.is_some()), "{case}: {out}{err}");
        assert_eq!(results_complete(&out), source.is_none(), "{case}: {out}");
        if let Some(source) = source {
            let wanted = format!("corp.example.com/own in go comes from {source} at v1.0.0");
            assert!(error_event(&out).1.contains(&wanted), "{case}: {out}");
        }
    }
}

#[test]
fn an_exception_for_an_unknown_set_fails_a_whole_run() {
    for (set, scope, unknown) in [
        ("go", "//...", false),
        ("goo", "//...", true),
        ("oci", "//...", true),
        ("trivy_config", "//...", true),
        ("//app/...", "//...", true),
        ("goo", "go", false),
    ] {
        let harness = go_harness("go-unknown-set");
        write_advisory(&harness, "go", GO_ADVISORY);
        harness.write_source(
            "security.toml",
            &format!(
                "[[exception]]\nadvisory = \"GHSA-go-0001\"\n\
                 package = \"github.com/example/lib\"\nset = \"{set}\"\nversions = \"1.1.0\"\n\
                 reason = \"reviewed\"\nexpires = \"2999-01-01\"\n"
            ),
        );
        let (code, out, err) = run_with(
            &["security", "--output=json", scope],
            &clean_runner(),
            &harness,
        );
        let found = findings(&out).len();
        if !unknown {
            let kept = usize::from(set != "go");
            assert_eq!(
                (code == 0i32, found),
                (kept == 0, kept),
                "{set}: {out}{err}"
            );
            continue;
        }
        let problem = ExceptionProblem::UnknownSet {
            set: set.to_owned(),
        };
        let (name, message) = error_event(&out);
        assert_eq!(
            (code, name.as_str(), message),
            (
                1i32,
                ErrorCode::AuditFailed.name(),
                format!(
                    "audit security: security.toml:1: GHSA-go-0001 on github.com/example/lib: {problem}"
                )
            ),
            "{set}: {out}{err}"
        );
    }
}

#[test]
fn consumer_go_missing_snapshot_fails_and_is_never_clean() {
    for extra in [None, Some("--offline")] {
        let harness = go_harness("go-missing");
        write_advisory(&harness, "pypi", NO_ADVISORIES);
        let runner = clean_runner();
        let mut argv = vec!["security", "--output=json"];
        argv.extend(extra);
        argv.push("go");
        let (code, out, err) = run_online(&argv, &runner, &harness);
        assert_ne!(code, 0i32, "{extra:?} {out}{err}");
        assert_unassessed(&out, "go", "go", extra.is_some());
    }
}

fn cpan_lock() -> String {
    dx_families::hub("cpan")
        .and_then(|hub| hub.lock.clone())
        .expect("cpan has a lock")
}

fn cpan_module() -> String {
    format!(
        "cpan = use_extension(\"@rules_dx//perl:extensions.bzl\", \"cpan\")\ncpan.lock(name = \"perl_app_cpan\", lock = \"//perl/third_party:{}\")\n",
        cpan_lock()
    )
}

fn cpan_harness(name: &str, release: &str) -> Harness {
    let harness = consumer_harness(name, &cpan_module(), false);
    harness.write_source(
        &format!("perl/third_party/{}", manifest_of(Ecosystem::Cpan)),
        "requires 'Mojolicious';\n",
    );
    harness.write_source(
        &format!("perl/third_party/{}", Ecosystem::Cpan.lockfile()),
        &format!(
            "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  {release}\n    pathname: S/SR/SRI/{release}.tar.gz\n    provides:\n      Mojolicious {}\n",
            release.trim_start_matches("Mojolicious-")
        ),
    );
    harness.write_dx_lock(
        &format!("perl/third_party/{}", cpan_lock()),
        "cpan",
        &serde_json::json!([{
            "name": "Mojolicious",
            "version": release.trim_start_matches("Mojolicious-"),
            "archives": [{
                "urls": [format!("https://example.com/{release}.tar.gz")],
                "sha256": MANIFEST_DIGEST,
                "strip_prefix": release,
            }],
        }]),
    );
    let records =
        advisory_fetch::cpan_records(&format!("{{\"dists\":{CPANSA}}}")).expect("cpan records");
    write_cached(
        &harness,
        "cpan",
        core::str::from_utf8(&records).expect("utf8"),
    );
    harness
}

#[test]
fn consumer_cpan_set_reads_its_snapshot_and_the_cpansa_advisories() {
    let harness = cpan_harness("cpan-vuln", "Mojolicious-7.57");
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "perl_app_cpan"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/CPANSA-Mojolicious-2018-03".to_owned(),
            format!("perl/third_party/{}", Ecosystem::Cpan.lockfile())
        )],
        "{out}"
    );
}

#[test]
fn consumer_cpan_set_with_the_patched_release_is_clean() {
    let harness = cpan_harness("cpan-clean", "Mojolicious-7.58");
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "perl_app_cpan"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(findings(&out), [], "{out}");
}

fn cabal_module() -> String {
    let v0 = named(Ecosystem::Cabal, "lock.json");
    format!(
        "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//hs:{v0}\")\n"
    )
}

#[test]
fn consumer_cabal_set_with_a_broken_lock_fails_and_is_never_clean() {
    let freeze = Ecosystem::Cabal.lockfile();
    let cases: [(&str, &[u8], String); 2] = [
        (
            freeze,
            b"constraints: any.base ==4.20.2.0\n\xff\n",
            format!("could not read hs/{freeze}: "),
        ),
        (
            freeze,
            b"constraints: any.base ==4.20.2.0,\n<<<<<<< HEAD\n             any.safe ==0.3.21\n=======\n             any.safe ==0.3.22\n>>>>>>> branch\n",
            format!("could not parse hs/{freeze}: "),
        ),
    ];
    for (name, bytes, reason) in cases {
        let harness = consumer_harness("cabal-broken", &cabal_module(), false);
        harness.write_source(
            &format!("hs/{freeze}"),
            "constraints: any.base ==4.20.2.0\n",
        );
        harness.write_source(
            &format!("hs/{}", named(Ecosystem::Cabal, "lock.json")),
            "{\"packages\":[{\"name\":\"base\",\"version\":\"4.20.2.0\"}]}\n",
        );
        fs::write(harness.workspace.join("hs").join(name), bytes).expect(name);
        write_advisory(&harness, "hackage", HACKAGE_ADVISORY);
        let (code, out, err) = run_with(
            &["security", "--output=json", "hackage"],
            &clean_runner(),
            &harness,
        );
        assert_ne!(code, 0i32, "{name}: {out}{err}");
        let (error_code, message) = error_event(&out);
        assert_eq!(error_code, "audit_failed", "{name}: {out}");
        assert!(message.contains(&reason), "{name}: {message}");
    }
}

#[test]
fn consumer_cabal_set_reads_its_freeze_and_the_hackage_snapshot() {
    let harness = consumer_harness("cabal-vuln", &cabal_module(), false);
    harness.write_source(
        &format!("hs/{}", manifest_of(Ecosystem::Cabal)),
        "packages: .\n",
    );
    harness.write_source(
        &format!("hs/{}", Ecosystem::Cabal.lockfile()),
        "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n",
    );
    harness.write_dx_lock(
        &format!("hs/{}", named(Ecosystem::Cabal, "lock.json")),
        "cabal",
        &serde_json::json!([]),
    );
    write_advisory(&harness, "hackage", HACKAGE_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json", "hackage"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        findings(&out),
        [(
            "vuln/HSEC-2026-0001".to_owned(),
            format!("hs/{}", Ecosystem::Cabal.lockfile())
        )],
        "{out}"
    );
}

#[test]
fn a_private_maven_repository_is_assessed_only_as_a_mirror() {
    let harness = maven_harness("maven-private");
    let lock = format!("third_party/{}", Ecosystem::Maven.lockfile());
    let own = "https://maven.example.com/central/";
    harness.write_source(
        &lock,
        &format!(
            r#"{{"artifacts": {{"com.example:lib": {{"version": "1.1"}}}}, "repositories": {{"{own}": ["com.example:lib"]}}}}"#
        ),
    );
    write_advisory(&harness, "maven", MAVEN_ADVISORY);
    let run = || run_with(&["security", "--output=json"], &clean_runner(), &harness);
    let (code, out, err) = run();
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(findings(&out), [], "{out}");
    let wanted = "com.example:lib in maven comes from the private registry https://maven.example.com#3ee640fcf9a61ac2c66477c46d4a7c61 at 1.1";
    assert!(out.contains(wanted), "{out}");
    harness.write_source(
        "security.toml",
        &format!("registry_mirrors = [\"{own}\"]\n"),
    );
    let (code_2, out_2, err_2) = run();
    assert_eq!(code_2, 1i32, "{out_2}{err_2}");
    assert_eq!(
        findings(&out_2),
        [("vuln/GHSA-maven-0001".to_owned(), lock)],
        "{out_2}"
    );
    assert!(!out_2.contains("incomplete assessment"), "{out_2}");
}
