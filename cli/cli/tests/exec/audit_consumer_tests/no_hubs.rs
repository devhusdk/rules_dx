use super::{clean_runner, error_event, run_with};
use crate::audit_live_tests::{AuditRunner, Reported, reported};
use crate::test_support::Harness;
use dx_adopt::dependency_sets::Ecosystem;
use dx_audit::AuditFamily;
use dx_error::code::ErrorCode;

fn hubless(name: &str) -> Harness {
    let harness = Harness::new(&format!("audit-no-hubs-{name}"));
    harness.write_source("MODULE.bazel", "module(name = \"rules_demo\")\n");
    harness.write_source("MODULE.bazel.lock", "{}\n");
    harness.write_source("dx.toml", "");
    harness
}

fn audit(harness: &Harness, runner: &AuditRunner, argv: &[&str]) -> (i32, String) {
    let mut words = argv.to_vec();
    words.push("--output=json");
    let (code, out, _err) = run_with(&words, runner, harness);
    (code, out)
}

#[test]
fn a_whole_workspace_with_nothing_to_audit_is_clean() {
    let harness = hubless("clean");
    for family in [AuditFamily::Security, AuditFamily::License] {
        for scope in [&[][..], &["//..."][..]] {
            let argv = [&[family.as_str()][..], scope].concat();
            let (code, out) = audit(&harness, &clean_runner(), &argv);
            assert_eq!(reported(code, &out), Reported::clean(family), "{argv:?}");
        }
    }
}

#[test]
fn secrets_are_still_reported() {
    let sarif = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"gitleaks"}},"results":[{"ruleId":"aws-key","message":{"text":"leak"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/app.py"}}}]}]}]}"#;
    let (code, out) = audit(
        &hubless("secrets"),
        &AuditRunner::with_sarif(Some(1i32), sarif),
        &["security", "//..."],
    );
    let found = reported(code, &out);
    assert_eq!(
        (found.exit, found.diagnostics.len()),
        (1i32, 1usize),
        "{out}"
    );
}

#[test]
fn a_lock_file_without_a_hub_is_an_error() {
    let locks = [
        Ecosystem::Cargo,
        Ecosystem::Uv,
        Ecosystem::Npm,
        Ecosystem::Pub,
    ];
    for ecosystem in locks {
        let harness = hubless(ecosystem.name());
        harness.write_source(&format!("app/{}", ecosystem.lockfile()), "");
        for family in ["security", "license"] {
            let (code, out) = audit(&harness, &clean_runner(), &[family, "//..."]);
            assert_eq!(
                (code, error_event(&out).0.as_str()),
                (2i32, ErrorCode::InvalidArguments.name()),
                "{family} {ecosystem:?}: {out}"
            );
        }
    }
}

#[test]
fn a_named_scope_is_an_error() {
    let harness = hubless("scope");
    for family in ["security", "license"] {
        let (code, out) = audit(&harness, &clean_runner(), &[family, "//app/..."]);
        assert_eq!(
            (code, error_event(&out).0.as_str()),
            (2i32, ErrorCode::InvalidArguments.name()),
            "{family}: {out}"
        );
    }
}
