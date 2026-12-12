use super::{NO_ADVISORIES, clean_runner, consumer_harness, manifest_of, run_with};
use crate::audit_live_tests::write_advisory;
use crate::test_support::Harness;
use dx_adopt::dependency_sets::Ecosystem;

const REACT_LOCK: &str = "lockfileVersion: '9.0'\n\npackages:\n\n  'react@18.2.0':\n    resolution: {integrity: sha512-abc}\n";
const REACT_ADVISORY: &str = r#"[{
        "id": "GHSA-react-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"ecosystem": "npm", "name": "react"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "18.0.0"}, {"fixed": "18.3.0"}]}]
        }]
    }]"#;

fn npm_module() -> String {
    let v0 = Ecosystem::Npm.lockfile();
    format!(
        "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"frontend\", pnpm_lock = \"//apps/web:{v0}\")\n"
    )
}

fn npm_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &npm_module(), false);
    harness.write_source(&format!("apps/web/{}", manifest_of(Ecosystem::Npm)), "{}\n");
    harness.write_source(
        &format!("apps/web/{}", Ecosystem::Npm.lockfile()),
        REACT_LOCK,
    );
    harness
}

#[test]
fn consumer_npm_set_reads_its_lock_and_the_npm_snapshot() {
    let harness = npm_harness("npm-vuln");
    write_advisory(&harness, "npm", REACT_ADVISORY);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(out.contains("vuln/GHSA-react-0001"), "{out}");
    assert!(
        out.contains(&format!("apps/web/{}", Ecosystem::Npm.lockfile())),
        "{out}"
    );
    assert!(!out.contains("pypi"), "{out}");
    harness.write_source(
        "security.toml",
        "schema_version = 1\n[[exception]]\nadvisory = \"GHSA-react-0001\"\n\
         package = \"react\"\nset = \"frontend\"\nversions = \">=18.0.0\"\n\
         reason = \"reviewed\"\nexpires = \"2999-01-01\"\n",
    );
    let (code_13, out_14, err_12) = run_with(
        &["security", "--output=json", "frontend"],
        &runner,
        &harness,
    );
    assert_eq!(code_13, 0i32, "{out_14}{err_12}");
    assert!(!out_14.contains("vuln/GHSA"), "{out_14}");
}

#[test]
fn consumer_npm_missing_snapshot_fails_and_is_never_clean() {
    let harness = npm_harness("npm-missing");
    write_advisory(&harness, "pypi", NO_ADVISORIES);
    let runner = clean_runner();
    let (code, out, err) = run_with(
        &["security", "--output=json", "--offline", "frontend"],
        &runner,
        &harness,
    );
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(out.contains("failed to assess frontend"), "{out}{err}");
    assert!(out.contains("npm advisories"), "{out}{err}");
    assert!(!out.contains("no advisory coverage"), "{out}");
    assert!(!out.contains("audit_security_clean"), "{out}");
}

#[test]
fn consumer_npm_license_reports_unknown_until_inventoried() {
    let harness = npm_harness("npm-license");
    let runner = clean_runner();
    let (code, out, err) = run_with(&["license", "--output=json", "frontend"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(out.contains("react"), "{code} {out}{err}");
    assert!(out.contains("UNKNOWN"), "{out}");
    harness.write_source(
        "license.toml",
        "schema_version = 1\n[policy.distributed]\nallow = [\"MIT\", \"Apache-2.0\"]\nreview = []\ndeny = []\n\n\
         [[inventory]]\npackage = \"react\"\nset = \"npm\"\nlicense = \"MIT\"\n\
         versions = \"18.2.0\"\ntext_present = true\n",
    );
    let (code_12, out_13, err_11) =
        run_with(&["license", "--output=json", "frontend"], &runner, &harness);
    assert_eq!(code_12, 0i32, "{out_13}{err_11}");
    assert!(!out_13.contains("UNKNOWN"), "{out_13}");
}
