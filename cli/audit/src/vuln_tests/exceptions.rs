use super::{advisories, advisory, exception, packages};
use crate::exception::{ExceptionProblem, RiskException};
use crate::vuln::{
    Advisory, AdvisoryKind, LockedPackage, VulnFinding, apply_exceptions, match_packages,
};

fn assert_exceptions_narrow(set: &str, name: &str, version: &str, covering: &str, outside: &str) {
    let id = format!("GHSA-{set}-exception");
    let packages = vec![LockedPackage::new(set, name, version)];
    let advisories = vec![advisory(set, &id, name, covering)];
    let (findings, _) = match_packages(&packages, &advisories);
    assert_eq!(findings.len(), 1, "{set}");
    let (unexempted, problems) = apply_exceptions(
        &findings,
        &[exception(set, &id, name, covering)],
        "2026-09-18",
    );
    assert!(problems.is_empty(), "{set}");
    assert!(unexempted.is_empty(), "{set}");
    let (unexempted_2, problems_2) = apply_exceptions(
        &findings,
        &[exception(set, &id, name, outside)],
        "2026-09-18",
    );
    assert!(problems_2.is_empty(), "{set}");
    assert_eq!(unexempted_2.len(), 1, "{set}");
}

#[test]
fn exceptions_narrow_with_ecosystem_semantics() {
    for (set, name, version, covering, outside) in [
        (
            "npm",
            "react",
            "18.2.0",
            ">=18.0.0 <18.3.0",
            ">=18.3.0 <19.0.0",
        ),
        (
            "go",
            "example.com/mod",
            "v1.2.4-0.20240101120000-abcdef123456",
            ">=v1.0.0, <v2.0.0",
            ">=v1.2.4, <v2.0.0",
        ),
        ("maven", "junit:junit", "4.13.2", "[4.0,5.0)", "[5.0,6.0)"),
        (
            "nuget",
            "Newtonsoft.Json",
            "13.0.1",
            "[12.0,13.0.2)",
            "[13.0.2,14.0)",
        ),
    ] {
        assert_exceptions_narrow(set, name, version, covering, outside);
    }
}

#[test]
fn scoped_set_exceptions_exempt_a_base_ecosystem_finding() {
    let packages = vec![LockedPackage::new("npm", "braces", "3.0.3")];
    let advisories = vec![Advisory {
        aliases: Vec::new(),
        severity: "high".to_owned(),
        ..advisory("npm", "GHSA-npm-scoped", "braces", "<=3.0.3")
    }];
    let (findings, _) = match_packages(&packages, &advisories);
    assert_eq!(findings.len(), 1);
    let scoped = RiskException {
        line: 0,
        reason: "No fixed release exists.".to_owned(),
        ..exception("npm-adopt", "GHSA-npm-scoped", "braces", "<=3.0.3")
    };
    let (unexempted, problems) = apply_exceptions(&findings, &[scoped], "2026-09-18");
    assert_eq!(problems, Vec::<ExceptionProblem>::new());
    assert_eq!(unexempted, Vec::<VulnFinding>::new());
}

#[test]
fn exceptions_exempt_only_matching_versioned_findings() {
    let (findings, _) = match_packages(&packages(), &advisories());
    let entry = exception("cargo", "GHSA-aaaa-bbbb-cccc", "serde", ">=1.0.0, <1.0.150");
    let (unexempted, problems) = apply_exceptions(&findings, &[entry], "2026-09-18");
    assert_eq!(problems, Vec::<ExceptionProblem>::new());
    assert_eq!(unexempted.len(), 1);
    assert_eq!(unexempted[0].package, "react");
}

#[test]
fn an_exception_accepts_only_the_advisory_and_the_package_it_names() {
    let locked = ["serde", "toml"].map(|name| LockedPackage::new("cargo", name, "1.0.0"));
    let known = [
        ("GHSA-one", "serde"),
        ("GHSA-two", "serde"),
        ("GHSA-one", "toml"),
    ]
    .map(|(id, package)| advisory("cargo", id, package, "*"));
    let (findings, _) = match_packages(&locked, &known);
    let accepted = exception("cargo", "GHSA-one", "serde", "*");
    let (unexempted, problems) = apply_exceptions(&findings, &[accepted], "2026-09-18");
    assert_eq!(problems, Vec::<ExceptionProblem>::new());
    let mut left: Vec<(&str, &str)> = unexempted
        .iter()
        .map(|finding| (finding.advisory.as_str(), finding.package.as_str()))
        .collect();
    left.sort_unstable();
    assert_eq!(left, [("GHSA-one", "toml"), ("GHSA-two", "serde")]);
    let gone = exception("cargo", "GHSA-two", "toml", "*");
    let (_, stale) = apply_exceptions(&findings, &[gone], "2026-09-18");
    assert_eq!(
        stale,
        [ExceptionProblem::Obsolete {
            advisory: "GHSA-two".to_owned(),
            package: "toml".to_owned(),
        }]
    );
}

#[test]
fn exception_problems_fail_and_obsolete_is_reported() {
    let (findings, _) = match_packages(&packages(), &advisories());
    let expired = RiskException {
        expires: "2026-01-01".to_owned(),
        line: 0,
        reason: "Old.".to_owned(),
        ..exception("cargo", "GHSA-aaaa-bbbb-cccc", "serde", ">=1.0.0, <1.0.150")
    };
    let (_, problems) = apply_exceptions(&findings, &[expired], "2026-09-18");
    assert_ne!(problems, Vec::<ExceptionProblem>::new());
    let obsolete = RiskException {
        line: 0,
        reason: "Stale.".to_owned(),
        ..exception("cargo", "GHSA-gone", "gone", "*")
    };
    let (_, problems_3) = apply_exceptions(&findings, &[obsolete], "2026-09-18");
    assert!(problems_3.iter().any(|item| matches!(
        item,
        ExceptionProblem::Obsolete {
            advisory: _advisory,
            package: _package
        }
    )));
}

#[test]
fn exceptions_with_malformed_scopes_do_not_exempt() {
    let packages = vec![LockedPackage::new("cargo", "serde", "1.0.100")];
    let advisories = vec![advisory("cargo", "GHSA-cargo-x", "serde", "<2.0.0")];
    let (findings, _) = match_packages(&packages, &advisories);
    assert_eq!(findings.len(), 1);
    let bad = exception("cargo", "GHSA-cargo-x", "serde", ">=1.0, <banana");
    let (unexempted, _) = apply_exceptions(&findings, &[bad], "2026-09-18");
    assert_eq!(unexempted.len(), 1);
}

#[test]
fn an_exception_for_an_unmaintained_advisory_is_not_obsolete() {
    let mut unmaintained = advisory("cargo", "RUSTSEC-2024-0388", "derivative", "*");
    unmaintained.kind = AdvisoryKind::Unmaintained;
    let pkgs = vec![LockedPackage::new("cargo", "derivative", "2.2.0")];
    let (findings, _) = match_packages(&pkgs, &[unmaintained]);
    assert_eq!(findings[0].kind, AdvisoryKind::Unmaintained);
    let accepted = exception("cargo", "RUSTSEC-2024-0388", "derivative", "*");
    let (_, problems) = apply_exceptions(&findings, &[accepted], "2026-09-18");
    assert!(problems.is_empty(), "{problems:?}");
}
