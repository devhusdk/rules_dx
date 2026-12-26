use super::advisory;
use crate::vuln::{
    LockedPackage, UnassessedReason, VersionScope, VulnFinding, interval_to_scope, match_packages,
    version_assess,
};

#[test]
fn malformed_scopes_and_versions_are_incomplete_in_every_ecosystem() {
    for (set, scope, version) in [
        ("cargo", ">=1.0, <banana", "1.0.0"),
        ("cargo", "<2", "banana"),
        ("go", "not a range", "1.0.0"),
        ("go", "<2", "banana"),
        ("maven", "[1.0,2.0", "1.5"),
        ("maven", "[1.0,2.0,3.0]", "1.5"),
        ("maven", ">=1.0", "1.5"),
        ("maven", "[2.0,1.0]", "1.5"),
        ("maven", "(1.0,1.0]", "1.0"),
        ("maven", "1.0 || 2.0", "2.0"),
        ("maven", "1.0 2.0", "3.0"),
        ("nuget", "1.*", "1.0"),
        ("nuget", "[1.0,2.0)", "1.0-a..b"),
        ("nuget", "[1.0]x", "1.0"),
        ("nuget", "[2.0,1.0]", "1.5"),
        ("nuget", "[1.0,1.0)", "1.0"),
        ("ruby", ">= 1.0", ""),
        ("ruby", ">= 1.0, banana", "1.0"),
        ("uv", "===1.0", "1.0"),
        ("uv", "=<2.0", "1.0"),
        ("uv", "=", "1.0"),
        ("uv", ">=1.0, <", "1.5"),
        ("hex", "===1.0.0", "1.0.0"),
        ("hex", "=>1.0.0", "2.0.0"),
        ("hex", ">=2.0.0, <banana", "1.0.0"),
        ("packagist", "=", "1.0.0"),
        ("cpan", "=<1.0", "0.5"),
        ("dub", "<2.0.0", "1.0.0"),
        ("dub", "=1.0.0 || =2.0.0", "2.0.0"),
        ("luarocks", ">=1.0-1", "1.0-1"),
        ("bazel", "=", "1.0"),
    ] {
        assert_eq!(
            version_assess(set, scope, version),
            VersionScope::Incomplete,
            "{set} {scope:?} {version:?}"
        );
    }
}

#[test]
fn well_formed_scopes_are_decided_in_every_ecosystem() {
    use VersionScope::{Affected, Unaffected};
    for (set, scope, version, want) in [
        ("maven", "[1.0,1.0]", "1.0", Affected),
        ("maven", "1.0", "1.0.0", Affected),
        ("maven", "1.0", "2.0", Unaffected),
        ("nuget", "[1.0,1.0]", "1.0", Affected),
        ("nuget", "[1.0,2.0)", "2.0", Unaffected),
        ("uv", "=v0.1.1d", "4.2.0", Unaffected),
        ("uv", "==1.0", "1.0.0", Affected),
        ("hex", "=main", "1.0.0", Unaffected),
        ("hex", ">=2.0.0, <3.0.0", "1.0.0", Unaffected),
        ("dub", "1.0.0", "1.0.0", Affected),
        ("dub", "=1.0.0", "1.0.0", Affected),
        ("dub", "==1.0.0", "1.0.0", Affected),
        ("dub", "=1.0.1", "1.0.0", Unaffected),
        ("dub", "*", "1.0.0", Affected),
        ("dub", "", "1.0.0", Unaffected),
        ("composer", ">=1.0, <2.0", "1.5.0", Affected),
        ("composer", ">=1.0, <2.0", "2.0.0", Unaffected),
        ("cabal", ">=0.3, <0.4", "0.3.21", Affected),
        ("swiftpm", "<1.5.0", "v1.4.0", Affected),
        ("uv", "*", "", Affected),
        ("julia", "*", "", Affected),
        ("composer", "*", "dev-main", Affected),
    ] {
        assert_eq!(
            version_assess(set, scope, version),
            want,
            "{set} {scope:?} {version:?}"
        );
    }
    for set in ["cargo", "npm", "go", "maven", "nuget", "ruby", "uv"] {
        assert_eq!(version_assess(set, "", "1.0.0"), Unaffected, "{set}");
    }
}

#[test]
fn malformed_advisories_mark_packages_unassessed_not_clean() {
    let packages = vec![
        LockedPackage::new("cargo", "serde", "1.0.0"),
        LockedPackage::new("go", "golang.org/x/net", "v1.0.0"),
        LockedPackage::new("maven", "org.example:lib", "1.5"),
        LockedPackage::new("nuget", "Newtonsoft.Json", "1.0"),
    ];
    let advisories = vec![
        advisory("cargo", "GHSA-cargo-bad", "serde", ">=1.0, <banana"),
        advisory("go", "GHSA-go-bad", "golang.org/x/net", "not a range"),
        advisory("maven", "GHSA-maven-bad", "org.example:lib", "[1.0,2.0"),
        advisory("nuget", "GHSA-nuget-bad", "Newtonsoft.Json", "1.*"),
    ];
    let (findings, unassessed) = match_packages(&packages, &advisories);
    assert_eq!(findings, Vec::<VulnFinding>::new());
    assert_eq!(unassessed.len(), 4);
    assert!(
        unassessed
            .iter()
            .all(|entry| entry.reason == UnassessedReason::VersionSyntax)
    );

    let mixed = vec![LockedPackage::new("npm", "lodash", "1.0.0")];
    let advisories_2 = vec![
        advisory("npm", "GHSA-npm-good", "lodash", "<2.0.0"),
        advisory("npm", "GHSA-npm-bad", "lodash", "1.x.3"),
    ];
    let (findings_3, unassessed_3) = match_packages(&mixed, &advisories_2);
    assert_eq!(findings_3.len(), 1);
    assert_eq!(findings_3[0].advisory, "GHSA-npm-good");
    assert_eq!(unassessed_3.len(), 1);
    assert_eq!(unassessed_3[0].reason, UnassessedReason::VersionSyntax);
}

#[test]
fn osv_shaped_scopes_are_never_incomplete() {
    let bound = |value: &str| Some(value.to_owned());
    let intervals = [
        (bound("0"), bound("1.2.3"), false),
        (None, bound("1.2.3"), false),
        (bound("1.0.0"), bound("1.2.3"), true),
        (bound("1.0.0"), None, false),
        (None, bound("1.2.3"), true),
        (None, None, false),
    ];
    for set in ["cargo", "npm", "go", "maven", "nuget", "ruby", "uv"] {
        let mut scopes: Vec<String> = intervals
            .iter()
            .map(|entry| {
                let (lower, upper, inclusive) = (&entry.0, &entry.1, &entry.2);
                interval_to_scope(set, lower.as_ref(), upper.as_ref(), *inclusive).expect("scope")
            })
            .collect();
        scopes.push(match set {
            "cargo" | "go" | "uv" => "=1.2.3".to_owned(),
            _ => "1.2.3".to_owned(),
        });
        for scope in &scopes {
            for version in ["0.5.0", "1.0.0", "1.2.3", "2.0.0"] {
                assert_ne!(
                    version_assess(set, scope, version),
                    VersionScope::Incomplete,
                    "{set} {scope} {version}"
                );
            }
        }
    }
}
