use super::advisory;
use crate::exception::cargo_assess;
use crate::vuln::{
    Advisory, LockedPackage, Unassessed, fixes_advisory, go_assess, interval_to_scope,
    match_packages, strip_go_v, version_affected,
};

#[test]
fn go_comparators_respect_partial_versions_and_zero_major_caret() {
    for (scope, version, expected) in [
        (">1.2.3", "1.2.4", true),
        (">1.2.3", "1.2.3", false),
        (">1.2", "1.3.0", true),
        (">1.2", "1.2.9", false),
        (">1", "2.0.0", true),
        (">1", "1.9.9", false),
        ("<1.2.3", "1.2.2", true),
        ("<1.2.3", "1.2.3", false),
        ("<1.2", "1.1.9", true),
        ("<1.2", "1.2.0", false),
        ("<1", "0.9.9", true),
        ("<1", "1.0.0", false),
        ("<=1.2.3", "1.2.3", true),
        ("<=1.2.3", "1.2.4", false),
        ("~1.2.3", "1.2.4", true),
        ("~1.2.3", "1.3.0", false),
        ("~1.2", "1.2.9", true),
        ("~1.2", "1.3.0", false),
        ("^1", "1.9.9", true),
        ("^1", "2.0.0", false),
        ("^1.2", "1.3.0", true),
        ("^0.2", "0.3.0", false),
        ("^0.2.3", "0.2.4", true),
        ("^0.2.3", "0.3.0", false),
        ("^0.0.3", "0.0.4", false),
        ("^0.0.3", "0.0.3", true),
        ("^0.0.3", "0.1.3", false),
        ("^0.2.3", "0.2.3", true),
        ("^0.2.3", "0.2.2", false),
        ("^1.2", "1.2.0", true),
        ("^1.2", "1.1.9", false),
        ("^1.2.3", "1.2.2", false),
        ("^1.2.3", "1.2.4", true),
        ("^1.2.3", "1.1.9", false),
        ("^1.2.3", "1.3.0", true),
        ("~1", "2.0.0", false),
        ("~1.2.3", "1.2.2", false),
        ("=1.2", "1.2.9", true),
        ("=1.2", "2.2.0", false),
    ] {
        assert_eq!(
            version_affected("go", scope, version),
            expected,
            "{scope} {version}"
        );
    }
    assert!(version_affected("unknown", " 1.0.0 ", "1.0.0"));
    assert!(!version_affected("unknown", "", ""));
}

#[test]
fn go_scopes_normalize_v_prefix_and_order_pseudo_versions() {
    use crate::vuln::VersionScope::{Affected, Incomplete, Unaffected};
    for (scope, version, want) in [
        (">=1.0.0, <2.0.0", "v1.5.0", Affected),
        (">=v1.0.0, <v2.0.0", "1.5.0", Affected),
        (">=v1.0.0, <v2.0.0", "v1.5.0", Affected),
        (">=v1.0.0, <v2.0.0", "v2.0.0", Unaffected),
        ("^v1.2.0", "v1.9.0", Affected),
        ("^v1.2.0", "v2.0.0", Unaffected),
        ("=v1.2.0", "v1.2.0", Affected),
        ("=v1.2.0", "v1.2.1", Unaffected),
        (
            ">=v0.0.0-20250930140053-2eb4fccefb52, <v99.0.0",
            "v0.0.0-20250930140053-2eb4fccefb52",
            Affected,
        ),
        (">=v1.0.0, <v3.0.0", "v2.0.0+incompatible", Affected),
        (
            ">=v1.0.0, <v2.0.0",
            "v1.2.4-0.20240101120000-abcdef123456",
            Affected,
        ),
        (
            ">=v1.0.0, <v1.2.4",
            "v1.2.4-0.20240101120000-abcdef123456",
            Affected,
        ),
        (
            ">=v1.2.4, <v2.0.0",
            "v1.2.4-0.20240101120000-abcdef123456",
            Unaffected,
        ),
        ("*", "v1.2.4-0.20240101120000-abcdef123456", Affected),
        ("^v1.2.0", "v1.9.0-0.20240101120000-abcdef123456", Affected),
        ("~v1.2.3", "v1.2.9-0.20240101120000-abcdef123456", Affected),
        (
            "~v1.2.3",
            "v1.3.0-0.20240101120000-abcdef123456",
            Unaffected,
        ),
        (
            "=v1.2.4",
            "v1.2.4-0.20240101120000-abcdef123456",
            Unaffected,
        ),
        ("=v2.0.0", "v2.0.0+incompatible", Affected),
        (
            ">=v1.0.0, <v3.0.0",
            "v2.0.0-0.20240101120000-abcdef123456+incompatible",
            Affected,
        ),
        ("not a range", "v1.2.0", Incomplete),
        (">=v1.0.0", "banana", Incomplete),
        ("", "v1.0.0", Unaffected),
        (">=v1.0.0", "", Incomplete),
    ] {
        assert_eq!(go_assess(scope, version), want, "{scope} {version}");
    }
    assert!(version_affected("go", ">=v1.0.0, <v2.0.0", "v1.5.0"));
    assert!(!version_affected("go", ">=v1.0.0, <v2.0.0", "v2.0.0"));
    assert!(version_affected(
        "go",
        ">=v1.0.0, <v2.0.0",
        "v1.2.4-0.20240101120000-abcdef123456"
    ));
}

#[test]
fn every_comparison_operator_is_read_by_the_shared_and_the_pypi_matcher() {
    for set in ["hex", "packagist", "opam", "cpan", "uv"] {
        for (scope, below, equal, above) in [
            (">=1.2.0", false, true, true),
            ("<=1.2.0", true, true, false),
            ("!=1.2.0", true, false, true),
            (">1.2.0", false, false, true),
            ("<1.2.0", true, false, false),
            ("==1.2.0", false, true, false),
            (">1.0.0,!=1.2.0", true, false, true),
        ] {
            for (version, want) in [("1.1.9", below), ("1.2.0", equal), ("1.2.1", above)] {
                assert_eq!(
                    version_affected(set, scope, version),
                    want,
                    "{set}: {scope} against {version}"
                );
            }
        }
    }
}

#[test]
fn cargo_scopes_exclude_go_pseudo_versions_as_prereleases() {
    assert_eq!(
        cargo_assess(">=1.0.0, <2.0.0", "1.2.4-0.20240101120000-abcdef123456"),
        crate::vuln::VersionScope::Unaffected
    );
}

#[test]
fn strip_go_v_drops_only_version_prefixes() {
    assert_eq!(strip_go_v("very"), "very");
    assert_eq!(strip_go_v(">=v1.0.0, <v2.0.0"), ">=1.0.0, <2.0.0");
}

#[test]
fn npm_ranges_cover_star_or_hyphen_and_prerelease() {
    assert!(version_affected("npm", "*", "18.2.0"));
    assert!(version_affected("npm", "1.2.7 || >=1.2.9 <2.0.0", "1.2.7"));
    assert!(version_affected("npm", "1.2.7 || >=1.2.9 <2.0.0", "1.2.9"));
    assert!(!version_affected("npm", "1.2.7 || >=1.2.9 <2.0.0", "1.2.8"));
    assert!(version_affected("npm", "1.2.3 - 2.3.4", "2.0.0"));
    assert!(!version_affected("npm", "1.2.3 - 2.3.4", "2.3.5"));
    assert!(version_affected("npm", ">=1.2.7 <1.3.0", "1.2.9"));
    assert!(!version_affected("npm", ">=1.2.7 <1.3.0", "1.3.0"));
    assert!(version_affected("npm", "1.2.3", "1.2.3"));
    assert!(!version_affected("npm", "1.2.3", "1.2.4"));
    assert!(!version_affected("npm", ">=1.0.0", "2.0.0-alpha"));
    assert!(version_affected(
        "npm",
        ">=1.0.0-alpha, <2.0.0",
        "1.0.0-alpha"
    ));
    assert!(version_affected("cargo", "1.2.0", "1.2.1"));
    assert!(!version_affected("cargo", "1.0.0 || 2.0.0", "1.0.0"));
    assert!(!version_affected("cargo", "1.2.3 - 2.3.4", "1.5.0"));
    assert!(!version_affected("npm", "", "1.2.3"));
    assert!(!version_affected("npm", "not a range", "1.2.3"));
    assert!(!version_affected("npm", ">=1.2.7 <1.3.0", "banana"));
}

#[test]
fn npm_range_advisories_report_findings() {
    let packages = vec![LockedPackage::new("npm", "react", "18.2.0")];
    let advisories = vec![
        Advisory {
            aliases: Vec::new(),
            fixed: vec!["18.3.0".to_owned()],
            severity: "high".to_owned(),
            ..advisory("npm", "GHSA-npm-range", "react", ">=18.0.0 <18.3.0")
        },
        Advisory {
            aliases: Vec::new(),
            severity: "high".to_owned(),
            ..advisory("npm", "GHSA-npm-miss", "react", ">=18.3.0 <19.0.0")
        },
    ];
    let (findings, unassessed) = match_packages(&packages, &advisories);
    assert_eq!(unassessed, Vec::<Unassessed>::new());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].advisory, "GHSA-npm-range");
    assert_eq!(findings[0].version, "18.2.0");
}

#[test]
fn advisory_intervals_order_prereleases_by_semver_precedence() {
    for (set, lower, upper, inclusive, version, want) in [
        ("cargo", Some("0.0.0-0"), None, false, "0.10.0-rc.9", true),
        ("cargo", None, None, false, "0.10.0-rc.9", true),
        ("cargo", None, Some("0.65"), false, "0.64.0-rc.1", true),
        ("cargo", None, Some("0.65"), false, "0.66.0-rc.1", false),
        ("cargo", None, Some("1.2.0-0"), false, "1.2.0-rc.1", false),
        ("cargo", None, Some("1.2.0"), true, "1.2.0-rc.1+b", true),
        ("npm", None, Some("2.0.0"), false, "1.5.0-beta.1", true),
        ("npm", None, Some("2.0.0"), false, "2.0.0-rc.1", true),
        ("npm", None, Some("2.0.0"), false, "2.1.0-rc.1", false),
        ("npm", Some("1.5.0"), None, false, "1.5.0-canary.3", false),
        ("npm", Some("1.5.0"), None, false, "1.6.0-canary.3", true),
        ("npm-adopt", None, None, false, "1.5.0-beta.1", true),
    ] {
        let [low, high] = [lower, upper].map(|bound| bound.map(str::to_owned));
        let family = if set == "cargo" { "cargo" } else { "npm" };
        let scope = interval_to_scope(family, low.as_ref(), high.as_ref(), inclusive)
            .expect("the family has a scope syntax");
        let (findings, unassessed) = match_packages(
            &[LockedPackage::new(set, "pkg", version)],
            &[advisory(set, "GHSA-pre", "pkg", &scope)],
        );
        assert_eq!(unassessed, Vec::<Unassessed>::new(), "{set} {scope}");
        assert_eq!(!findings.is_empty(), want, "{set} {scope} {version}");
    }
}

#[test]
fn a_prerelease_update_fixes_an_advisory_only_outside_its_interval() {
    let advisories = [advisory("npm", "GHSA-pre", "pkg", ">=1.0.0, <2.0.0")];
    for (current, latest, want) in [
        ("1.5.0-beta.1", "2.0.0", true),
        ("1.5.0", "2.0.0-rc.1", false),
        ("1.5.0", "2.0.1-rc.1", true),
    ] {
        assert_eq!(
            fixes_advisory(&advisories, "pkg", current, latest),
            want,
            "{current} to {latest}"
        );
    }
}
