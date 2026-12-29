use super::{advisory, exception};
use crate::exception::{ExceptionProblem, RiskException};
use crate::vuln::{
    Advisory, LockedPackage, Unassessed, VersionScope, VulnFinding, apply_exceptions,
    match_packages, nuget_assess, nuget_compare, nuget_version_eq,
};
use core::cmp::Ordering;

#[test]
fn nuget_version_ordering_follows_upstream_subset() {
    assert_eq!(nuget_compare("1.0", "1.0.0"), Ordering::Equal);
    assert_eq!(nuget_compare("1.0", "1.0.0.0"), Ordering::Equal);
    assert!(nuget_version_eq("1.0", "1.0.0"));
    assert!(nuget_version_eq("1.00", "1.0.0.0"));
    assert!(nuget_version_eq("1.01.1", "1.1.1"));
    assert!(nuget_version_eq("1.0.0.0", "1.0.0"));
    assert!(nuget_version_eq("10.1.201", "10.1.201.0"));
    assert!(nuget_version_eq("1.0.7+r3456", "1.0.7"));
    assert_eq!(nuget_compare("1.0.0+build", "1.0.0"), Ordering::Equal);
    assert_eq!(nuget_compare("1.10", "1.9"), Ordering::Greater);
    assert_eq!(nuget_compare("2.0.0.1", "2.0.0"), Ordering::Greater);
    assert_eq!(nuget_compare("1.0.0", "1.0.0.1"), Ordering::Less);
    assert_eq!(nuget_compare("1.0.0", "1.0.0-alpha"), Ordering::Greater);
    assert_eq!(nuget_compare("1.0.0-alpha", "1.0.0"), Ordering::Less);
    assert_eq!(
        nuget_compare("1.0.0-alpha.9", "1.0.0-alpha.10"),
        Ordering::Less
    );
    assert_eq!(nuget_compare("1.0.0-1", "1.0.0-alpha"), Ordering::Less);
    assert!(nuget_version_eq("1.0.0-alpha", "1.0.0-Alpha"));
    assert!(nuget_version_eq("1.0.0-ALPHA", "1.0.0-alpha"));
    assert_eq!(
        nuget_compare("1.0.0-alpha", "1.0.0-alpha.1"),
        Ordering::Less
    );
    assert_eq!(
        nuget_compare("1.0.0-beta", "1.0.0-alpha"),
        Ordering::Greater
    );
    assert_eq!(nuget_compare("2.0.0-alpha", "1.9.9"), Ordering::Greater);
}

#[test]
fn nuget_ranges_cover_intervals_minimums_and_edges() {
    assert_eq!(nuget_assess("[1.0,2.0]", "1.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("[1.0,2.0]", "2.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("(1.0,2.0)", "1.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("(1.0,2.0)", "2.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("[1.0,2.0)", "1.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("[1.0,2.0)", "2.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("(1.0,2.0]", "2.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("(1.0,2.0]", "1.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("[1.0,)", "1.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("[1.0,)", "9.9"), VersionScope::Affected);
    assert_eq!(nuget_assess("[1.0,)", "0.9"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("(1.0,)", "1.0.1"), VersionScope::Affected);
    assert_eq!(nuget_assess("(1.0,)", "1.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("(,1.0]", "1.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("(,1.0]", "1.0.1"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("(,1.0)", "0.9"), VersionScope::Affected);
    assert_eq!(nuget_assess("(,1.0)", "1.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("[1.0]", "1.0.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("[1.0]", "1.0.1"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("(1.0)", "1.0"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("[1.0)", "1.0"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("(1.0]", "1.0"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("1.2.0", "1.2.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("1.0", "1.0.0"), VersionScope::Affected);
    assert_eq!(nuget_assess("1.0", "1.0.1"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("1.0", "0.9"), VersionScope::Unaffected);
    assert_eq!(nuget_assess(">=1.0.0", "1.2.0"), VersionScope::Incomplete);
    assert_eq!(
        nuget_assess("[1.0,2.0)", "2.0.0-beta"),
        VersionScope::Affected
    );
    assert_eq!(nuget_assess("[1.0,2.0)", "2.0.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("", "1.0"), VersionScope::Unaffected);
    assert_eq!(nuget_assess("[1.0,2.0)", ""), VersionScope::Incomplete);
    assert_eq!(nuget_assess("[1.0,2.0", "1.5"), VersionScope::Incomplete);
    assert_eq!(
        nuget_assess("[1.0,2.0,3.0]", "1.5"),
        VersionScope::Incomplete
    );
    assert_eq!(nuget_assess("(,)", "1.0"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("[]", "1.0"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("1.*", "1.5.0"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("[1.*,2.0)", "1.5.0"), VersionScope::Incomplete);
    assert_eq!(
        nuget_assess("(,1.0],[1.2,)", "1.0"),
        VersionScope::Incomplete
    );
    assert_eq!(
        nuget_assess("[1.0]", "not-a-version"),
        VersionScope::Incomplete
    );
    assert_eq!(
        nuget_assess("not-a-version", "1.0.0"),
        VersionScope::Incomplete
    );
}

#[test]
fn nuget_malformed_versions_and_bounds_fail_closed() {
    assert_eq!(nuget_compare("", "1.0"), Ordering::Equal);
    assert_eq!(nuget_compare(&"1".repeat(300), "1.0"), Ordering::Equal);
    assert_eq!(nuget_compare("banana", "1.0"), Ordering::Equal);
    assert!(!nuget_version_eq("", "1.0"));
    assert!(!nuget_version_eq("1.0", &"1".repeat(300)));
    assert_eq!(nuget_assess("[1.0,2.0)", "1.*"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("[1.0,2.0)", "+"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("[1.0,2.0)", "-1.0"), VersionScope::Incomplete);
    assert_eq!(
        nuget_assess("[1.0,2.0)", "1.2.3.4.5"),
        VersionScope::Incomplete
    );
    assert_eq!(nuget_assess("[1.0,2.0)", "1.0-"), VersionScope::Incomplete);
    assert_eq!(
        nuget_assess("[1.0,2.0)", "1.0-a b"),
        VersionScope::Incomplete
    );
    assert_eq!(
        nuget_assess("[1.0,2.0)", "1.0-a..b"),
        VersionScope::Incomplete
    );
    assert_eq!(
        nuget_assess("[1.0,2.0)", "1.0-a_b"),
        VersionScope::Incomplete
    );
    assert_eq!(
        nuget_assess(&"1".repeat(5000), "1.0"),
        VersionScope::Incomplete
    );
    assert_eq!(nuget_assess("[ ]", "1.0"), VersionScope::Incomplete);
    assert_eq!(nuget_assess("[banana]", "1.0"), VersionScope::Incomplete);
    assert_eq!(
        nuget_assess(&format!("[{},2.0)", "1".repeat(300)), "1.0"),
        VersionScope::Incomplete
    );
    assert_eq!(
        nuget_assess("[banana,2.0)", "1.0"),
        VersionScope::Incomplete
    );
    assert_eq!(
        nuget_assess("[1.0,banana)", "1.0"),
        VersionScope::Incomplete
    );
}

#[test]
fn nuget_prerelease_labels_compare_numeric_then_alpha_upstream() {
    assert_eq!(nuget_compare("1.0-1.beta", "1.0-1.beta"), Ordering::Equal);
    assert_eq!(nuget_compare("1.0-alpha", "1.0-2"), Ordering::Greater);
    assert_eq!(nuget_compare("1.0-00", "1.0-0"), Ordering::Equal);
    assert_eq!(
        nuget_assess("[1.0,2.0)", "1.0-00"),
        VersionScope::Unaffected
    );
}

#[test]
fn nuget_range_advisories_report_findings() {
    let packages = vec![LockedPackage::new("nuget", "Newtonsoft.Json", "13.0.1")];
    let advisories = vec![
        Advisory {
            aliases: Vec::new(),
            fixed: vec!["13.0.2".to_owned()],
            severity: "high".to_owned(),
            ..advisory(
                "nuget",
                "GHSA-nuget-range",
                "Newtonsoft.Json",
                "[12.0,13.0.2)",
            )
        },
        Advisory {
            aliases: Vec::new(),
            severity: "high".to_owned(),
            ..advisory(
                "nuget",
                "GHSA-nuget-miss",
                "Newtonsoft.Json",
                "[13.0.2,14.0)",
            )
        },
    ];
    let (findings, unassessed) = match_packages(&packages, &advisories);
    assert_eq!(unassessed, Vec::<Unassessed>::new());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].advisory, "GHSA-nuget-range");
    assert_eq!(findings[0].version, "13.0.1");
}

fn nuget_package(name: &str) -> LockedPackage {
    LockedPackage::new("nuget", name, "12.0.1")
}

fn nuget_advisory(package: &str) -> Advisory {
    Advisory {
        aliases: Vec::new(),
        severity: "high".to_owned(),
        ..advisory("nuget", "GHSA-nuget-case", package, "(,13.0.1)")
    }
}

#[test]
fn nuget_package_ids_match_case_insensitively() {
    let advisories = vec![nuget_advisory("Newtonsoft.Json")];
    let (lower, _) = match_packages(&[nuget_package("newtonsoft.json")], &advisories);
    let (exact, _) = match_packages(&[nuget_package("Newtonsoft.Json")], &advisories);
    assert_eq!(lower.len(), 1);
    assert_eq!(exact.len(), 1);
    assert_eq!(lower[0].package, "newtonsoft.json");
    assert_eq!(lower[0].advisory, exact[0].advisory);
}

#[test]
fn nuget_distinct_and_malformed_ids_do_not_match() {
    let advisories = vec![nuget_advisory("Newtonsoft.Json")];
    for name in ["Newtonsoft.Json.Bson", "", "  "] {
        let (findings, _) = match_packages(&[nuget_package(name)], &advisories);
        assert!(findings.is_empty(), "{name:?}");
    }
    let (findings, _) = match_packages(&[nuget_package("Newtonsoft.Json")], &[nuget_advisory("")]);
    assert_eq!(findings, Vec::<VulnFinding>::new());
}

#[test]
fn case_sensitive_ecosystems_keep_exact_identity() {
    let mut package = nuget_package("Foo");
    package.set = "npm".to_owned();
    let mut advisory = nuget_advisory("foo");
    advisory.set = "npm".to_owned();
    advisory.versions = "<=12.0.1".to_owned();
    let (findings, _) = match_packages(&[package], &[advisory]);
    assert_eq!(findings, Vec::<VulnFinding>::new());
}

#[test]
fn nuget_exceptions_match_case_insensitively_without_widening() {
    let (findings, _) = match_packages(
        &[nuget_package("newtonsoft.json")],
        &[nuget_advisory("Newtonsoft.Json")],
    );
    let exception = |package: &str, versions: &str| RiskException {
        line: 0,
        reason: "No fixed release exists.".to_owned(),
        ..exception("nuget", "GHSA-nuget-case", package, versions)
    };
    let (left, problems) = apply_exceptions(
        &findings,
        &[exception("NEWTONSOFT.JSON", "(,13.0.0)")],
        "2026-09-18",
    );
    assert_eq!(problems, Vec::<ExceptionProblem>::new());
    assert_eq!(left, Vec::<VulnFinding>::new());
    let (left_2, _) = apply_exceptions(
        &findings,
        &[exception("NEWTONSOFT.JSON", "[13.0.0,)")],
        "2026-09-18",
    );
    assert_eq!(left_2.len(), 1);
}

#[test]
fn a_nuget_advisory_never_matches_a_powershell_module_of_the_same_name_and_version() {
    let module = LockedPackage::new("powershell", "ExampleModule", "1.2.3");
    let advisory = Advisory {
        aliases: Vec::new(),
        fixed: vec!["2.0.0".to_owned()],
        severity: "high".to_owned(),
        ..advisory(
            "nuget",
            "GHSA-collision-0001",
            "ExampleModule",
            "[1.0.0, 2.0.0)",
        )
    };
    let (findings, unassessed) = match_packages(&[module], &[advisory]);
    assert_eq!(findings, Vec::<VulnFinding>::new());
    assert_eq!(unassessed, Vec::<Unassessed>::new());
}
