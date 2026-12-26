use super::{
    NO_ADVISORIES, clean_runner, consumer_harness, diagnostics, run_with, text, uv_module,
};
use crate::audit_live_tests::{AuditRunner, hermetic_trivy, write_advisory};
use crate::test_support::{Harness, event_codes, json_events};
use std::fs;
use std::path::Path;

fn image_findings(out: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = diagnostics(out)
        .iter()
        .map(|diagnostic| (text(&diagnostic["rule"]), text(&diagnostic["severity"])))
        .collect();
    found.sort();
    found
}

fn image_rows(out: &str) -> Vec<String> {
    json_events(out)
        .iter()
        .filter(|event| event["event"] == "error" || event["code"] == "audit_security_clean")
        .flat_map(|event| {
            text(&event["message"])
                .split("; ")
                .filter(|part| part.starts_with("image "))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn high(advisory: &str) -> (String, String) {
    (format!("trivy/{advisory}"), "error".to_owned())
}

const DEBIAN_REPORT: &str = r#"{"SchemaVersion":2,"ArtifactType":"container_image","Results":[
        {"Target":"layout (debian 11.6)","Class":"os-pkgs","Type":"debian","Vulnerabilities":[
        {"VulnerabilityID":"CVE-2022-3602","PkgName":"libssl1.1","InstalledVersion":"1.1.1n-0+deb11u3","FixedVersion":"1.1.1n-0+deb11u4","Severity":"HIGH"},
        {"VulnerabilityID":"CVE-2023-0286","PkgName":"libssl1.1","InstalledVersion":"1.1.1n-0+deb11u3","FixedVersion":"1.1.1n-0+deb11u4","Severity":"HIGH"}]}]}"#;
const MEDIUM_REPORT: &str = r#"{"Results":[{"Vulnerabilities":[
        {"VulnerabilityID":"CVE-2024-0003","PkgName":"zlib1g","InstalledVersion":"1.2.11","Severity":"MEDIUM"}]}]}"#;

fn audit_image(
    name: &str,
    report: &str,
    security: Option<&str>,
    extra: &[&str],
) -> (i32, String, AuditRunner, Harness) {
    let harness = consumer_harness(name, &uv_module(), true);
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    if let Some(text) = security {
        harness.write_source("security.toml", text);
    }
    harness.query.script_images("//app:image_config\n");
    harness
        .query
        .script_images("bazel-out/k8-fastbuild/bin/app/image.tar\n");
    harness
        .query
        .script_info(&harness.temp.join("execroot").to_string_lossy());
    let runner = AuditRunner {
        trivy_report: Some(report.to_owned()),
        ..clean_runner()
    };
    let mut argv = vec!["security", "--output=json"];
    argv.extend_from_slice(extra);
    let (code, out, _) = run_with(&argv, &runner, &harness);
    (code, out, runner, harness)
}

#[test]
fn consumer_security_reports_each_image_finding_with_one_row_and_fails_on_high() {
    let (code, out, runner, harness) = audit_image("image-row", DEBIAN_REPORT, None, &[]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        image_findings(&out),
        [high("CVE-2022-3602"), high("CVE-2023-0286")],
        "{out}"
    );
    assert_eq!(
        image_rows(&out),
        ["image //app:image: 0 critical, 2 high, 0 medium, 0 low, 0 unscored"],
        "{out}"
    );
    let calls = runner.calls.borrow();
    let build = calls
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == "build"))
        .expect("build");
    assert!(
        build
            .iter()
            .any(|arg| arg == "--output_groups=dx_oci_image")
    );
    assert!(build.iter().any(|arg| arg == "//app:image_config"));
    let trivy = calls
        .iter()
        .find(|argv| argv[0] == hermetic_trivy() && argv.iter().any(|arg| arg == "--input"))
        .expect("trivy");
    let cache = harness.workspace.join(format!(
        ".cache/dx/advisory/{}/trivy",
        super::super::test_support::TEST_AUDIT_TODAY
    ));
    assert!(
        trivy
            .windows(2)
            .any(|pair| matches!(pair, [flag, value] if flag == "--cache-dir" && Path::new(value) == cache)),
        "{trivy:?}"
    );
    assert!(
        calls
            .iter()
            .any(|argv| argv.iter().any(|arg| arg == "--download-db-only")),
        "{calls:?}"
    );
    let image = trivy.last().expect("image");
    assert_eq!(
        Path::new(image),
        harness
            .temp
            .join("execroot/bazel-out/k8-fastbuild/bin/app/image.tar"),
        "{trivy:?}"
    );
    let expressions = harness.query.expressions.borrow();
    assert!(
        expressions
            .iter()
            .any(|expression| expression == "kind(\"_oci_config\", set(\"//...\"))"),
        "{expressions:?}"
    );
}

#[test]
fn a_folder_scope_without_locks_still_scans_its_images() {
    let (code, out, _, harness) =
        audit_image("image-folder", DEBIAN_REPORT, None, &["apps/frontend"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        image_findings(&out),
        [high("CVE-2022-3602"), high("CVE-2023-0286")],
        "{out}"
    );
    let expressions = harness.query.expressions.borrow();
    assert!(
        expressions
            .iter()
            .any(|expression| expression == "kind(\"_oci_config\", set(\"//apps/frontend/...\"))"),
        "{expressions:?}"
    );
}

#[test]
fn consumer_security_passes_bazel_options_to_the_image_build() {
    let (code, out, runner, _) = audit_image(
        "image-options",
        MEDIUM_REPORT,
        None,
        &["--fail-on=error", "--", "--config=ci", "--jobs=3"],
    );
    assert_eq!(code, 0i32, "{out}");
    let calls = runner.calls.borrow();
    let build = calls
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == "build"))
        .expect("build");
    let position = |word: &str| build.iter().position(|arg| arg == word);
    let label = position("//app:image_config").expect("label");
    for option in ["--config=ci", "--jobs=3"] {
        assert!(
            position(option).is_some_and(|at| at < label),
            "{option}: {build:?}"
        );
    }
}

#[test]
fn consumer_unscored_image_finding_is_reported_and_fails_at_error() {
    let report = r#"{"Results":[{"Vulnerabilities":[
        {"VulnerabilityID":"CVE-2026-0001","PkgName":"zlib1g","InstalledVersion":"1.2.11","Severity":"UNKNOWN"},
        {"VulnerabilityID":"CVE-2024-0004","PkgName":"zlib1g","InstalledVersion":"1.2.11","Severity":"LOW"}]}]}"#;
    let (code, out, _, _) = audit_image("image-unscored", report, None, &["--fail-on=error"]);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        image_findings(&out),
        [
            ("trivy/CVE-2024-0004".to_owned(), "info".to_owned()),
            high("CVE-2026-0001")
        ],
        "{out}"
    );
    assert_eq!(
        image_rows(&out),
        ["image //app:image: 0 critical, 0 high, 0 medium, 1 low, 1 unscored"],
        "{out}"
    );
}

#[test]
fn consumer_an_empty_fail_on_reports_image_findings_without_failing() {
    let (code, out, _, _) = audit_image(
        "image-no-fail-on",
        DEBIAN_REPORT,
        Some("fail_on = []\n"),
        &[],
    );
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(
        image_findings(&out),
        [
            ("trivy/CVE-2022-3602".to_owned(), "info".to_owned()),
            ("trivy/CVE-2023-0286".to_owned(), "info".to_owned())
        ],
        "{out}"
    );
}

#[test]
fn consumer_image_findings_below_fail_on_pass() {
    let (code, out, _, _) = audit_image("image-medium", MEDIUM_REPORT, None, &[]);
    assert_eq!(code, 1i32, "{out}");
    let (code_4, out_4, _, _) =
        audit_image("image-fail-on", MEDIUM_REPORT, None, &["--fail-on=error"]);
    assert_eq!(code_4, 0i32, "{out_4}");
    assert_eq!(
        image_findings(&out_4),
        [("trivy/CVE-2024-0003".to_owned(), "warning".to_owned())],
        "{out_4}"
    );
    assert_eq!(
        image_rows(&out_4),
        ["image //app:image: 0 critical, 0 high, 1 medium, 0 low, 0 unscored"],
        "{out_4}"
    );
}

#[test]
fn consumer_a_label_pattern_exception_covers_image_findings() {
    let entry = |advisory: &str| {
        format!(
            "[[exception]]\nadvisory = \"{advisory}\"\npackage = \"libssl1.1\"\npath = \"//app/...\"\nversions = \"*\"\nreason = \"base image\"\nexpires = \"2999-01-01\"\n"
        )
    };
    let security = format!("{}{}", entry("CVE-2022-3602"), entry("CVE-2023-0286"));
    let (code, out, _, _) = audit_image("image-excepted", DEBIAN_REPORT, Some(&security), &[]);
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(image_findings(&out), [], "{out}");
    assert_eq!(
        image_rows(&out),
        ["image //app:image: 0 critical, 0 high, 0 medium, 0 low, 0 unscored"],
        "{out}"
    );
}

#[test]
fn consumer_accept_writes_an_exception_for_an_image_finding() {
    let accept = [
        "--accept",
        "CVE-2022-3602:libssl1.1",
        "--reason",
        "reviewed",
        "--expires",
        "2999-01-01",
    ];
    let (code, out, runner, harness) = audit_image("image-accept", DEBIAN_REPORT, None, &accept);
    assert_eq!(code, 0i32, "{out}");
    let path = harness.workspace.join("security.toml");
    let written = fs::read_to_string(&path).expect("security.toml");
    let policy = dx_audit::exception::load_security(Some(&written)).expect("security.toml");
    let accepted: Vec<(&str, &str, (&str, &str), &str)> = policy
        .exceptions
        .iter()
        .map(|exception| {
            (
                exception.advisory.as_str(),
                exception.package.as_str(),
                exception.target.entry(),
                exception.versions.as_str(),
            )
        })
        .collect();
    assert_eq!(
        accepted,
        [(
            "CVE-2022-3602",
            "libssl1.1",
            ("path", "//app:image"),
            "1.1.1n-0+deb11u3"
        )],
        "{written}"
    );

    let rescript = || {
        harness.query.script_images("//app:image_config\n");
        harness
            .query
            .script_images("bazel-out/k8-fastbuild/bin/app/image.tar\n");
    };
    rescript();
    let (code_3, out_3, err) = run_with(&["security", "--output=json"], &runner, &harness);
    assert_eq!(
        image_findings(&out_3),
        [high("CVE-2023-0286")],
        "{out_3}{err}"
    );
    assert_ne!(code_3, 0i32);

    rescript();
    let mut again = vec!["security", "--output=json"];
    again.extend_from_slice(&accept);
    let (code_2, out_2, err_2) = run_with(&again, &runner, &harness);
    assert_eq!(code_2, 0i32, "{out_2}{err_2}");
    assert_eq!(fs::read_to_string(&path).expect("security.toml"), written);
}

#[test]
fn consumer_without_oci_deploy_builds_nothing() {
    let harness = consumer_harness("no-image", &uv_module(), true);
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let runner = clean_runner();
    let (code, out, err) = run_with(&["security", "--output=json"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        event_codes(&json_events(&out)),
        ["audit_security_clean"],
        "{out}"
    );
    assert_eq!(image_rows(&out), Vec::<String>::new(), "{out}");
    assert!(
        !runner
            .calls
            .borrow()
            .iter()
            .any(|argv| argv.iter().any(|arg| arg == "build")),
        "{:?}",
        runner.calls.borrow()
    );
}
