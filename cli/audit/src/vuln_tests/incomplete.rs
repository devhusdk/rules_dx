use super::advisory;
use crate::exception::cargo_assess;
use crate::vuln::{
    LockedPackage, REASON_VERSION_SYNTAX, VersionScope, VulnFinding, go_assess, interval_to_scope,
    match_packages, maven_assess, nuget_assess, version_assess,
};

#[test]
fn unparseable_scopes_and_versions_are_incomplete_per_ecosystem() {
    for (scope, version) in [(">=1.0, <banana", "1.0.0"), ("<2", "banana")] {
        assert_eq!(
            cargo_assess(scope, version),
            VersionScope::Incomplete,
            "{scope} {version}"
        );
    }
    for (scope, version) in [("not a range", "1.0.0"), ("<2", "banana")] {
        assert_eq!(
            go_assess(scope, version),
            VersionScope::Incomplete,
            "{scope} {version}"
        );
    }
    for (scope, version) in [
        ("[1.0,2.0", "1.5"),
        ("[1.0,2.0,3.0]", "1.5"),
        (">=1.0", "1.5"),
    ] {
        assert_eq!(
            maven_assess(scope, version),
            VersionScope::Incomplete,
            "{scope} {version}"
        );
    }
    for (scope, version) in [("1.*", "1.0"), ("[1.0,2.0)", "1.0-a..b"), ("[1.0]x", "1.0")] {
        assert_eq!(
            nuget_assess(scope, version),
            VersionScope::Incomplete,
            "{scope} {version}"
        );
    }
    for set in ["cargo", "npm", "go", "maven", "nuget", "ruby", "uv"] {
        assert_eq!(
            version_assess(set, "", "1.0.0"),
            VersionScope::Unaffected,
            "{set}"
        );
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
            .all(|entry| entry.reason == REASON_VERSION_SYNTAX)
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
    assert_eq!(unassessed_3[0].reason, REASON_VERSION_SYNTAX);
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
