use super::advisory;
use crate::vuln::{
    Advisory, LockedPackage, Unassessed, VersionScope, match_packages, maven_assess, maven_compare,
    maven_version_eq,
};
use core::cmp::Ordering;

#[test]
fn maven_version_ordering_follows_upstream_subset() {
    assert_eq!(maven_compare("1.0", "1.0.0"), Ordering::Equal);
    assert!(maven_version_eq("1.0", "1.0.0"));
    assert!(!maven_version_eq("", "0"));
    assert!(!maven_version_eq("0", " "));
    assert!(maven_version_eq("1.ga", "1"));
    assert!(maven_version_eq("1-final", "1"));
    assert!(maven_version_eq("1.0.0-foo.0.0", "1-foo"));
    assert!(maven_version_eq("1-a1", "1-alpha-1"));
    assert_eq!(maven_compare("1-alpha", "1-beta"), Ordering::Less);
    assert_eq!(maven_compare("1-beta", "1-milestone"), Ordering::Less);
    assert_eq!(maven_compare("1-milestone", "1-rc"), Ordering::Less);
    assert_eq!(maven_compare("1-rc", "1-snapshot"), Ordering::Less);
    assert_eq!(maven_compare("1-snapshot", "1"), Ordering::Less);
    assert_eq!(maven_compare("1", "1-sp"), Ordering::Less);
    assert_eq!(maven_compare("1", "1-foo"), Ordering::Less);
    assert_eq!(maven_compare("5.aardvark", "5.zebra"), Ordering::Less);
    assert_eq!(maven_compare("1-K", "1.7"), Ordering::Less);
    assert_eq!(maven_compare("1-foo2", "1-foo10"), Ordering::Less);
    assert_eq!(maven_compare("1.foo", "1-foo"), Ordering::Equal);
    assert_eq!(maven_compare("1-1", "1.1"), Ordering::Less);
    assert_eq!(maven_compare("1", "1.1"), Ordering::Less);
    assert_eq!(maven_compare("2.0-rc1", "2.0"), Ordering::Less);
    assert_eq!(maven_compare("1.10", "1.9"), Ordering::Greater);
}

#[test]
fn maven_ordering_matches_comparable_version() {
    assert_eq!(maven_compare("1.0.0.beta", "1-beta"), Ordering::Equal);
    assert_eq!(maven_compare("2.0.0.beta", "2-beta"), Ordering::Equal);
    assert_eq!(maven_compare("1.0.0.X1", "1.0.0-X1"), Ordering::Equal);
    assert!(maven_version_eq("1.0.0.Final", "1.0.0"));
    assert!(maven_version_eq("2.4.0.RELEASE", "2.4.0"));
    assert!(maven_version_eq("1.0.0-cr1", "1.0.0-rc1"));
    assert!(maven_version_eq("1.0.0-M1", "1.0.0-milestone-1"));
    assert_eq!(maven_compare("1.0_rc1", "1.0"), Ordering::Greater);
    assert_eq!(maven_compare("1.0_rc1", "1.0-cr1"), Ordering::Greater);
    assert_eq!(maven_compare("0-rc", "0.milestone"), Ordering::Greater);
    assert_eq!(maven_compare("1.0.0.beta", "1-alpha"), Ordering::Greater);
    assert_eq!(
        maven_compare("1.0.0-beta", "1.0.0-alpha"),
        Ordering::Greater
    );
}

#[test]
fn maven_ranges_cover_intervals_unions_and_edges() {
    assert_eq!(maven_assess("[1.0,2.0]", "1.0"), VersionScope::Affected);
    assert_eq!(maven_assess("[1.0,2.0]", "2.0"), VersionScope::Affected);
    assert_eq!(maven_assess("(1.0,2.0)", "1.0"), VersionScope::Unaffected);
    assert_eq!(maven_assess("(1.0,2.0)", "2.0"), VersionScope::Unaffected);
    assert_eq!(maven_assess("[1.0,2.0)", "1.0"), VersionScope::Affected);
    assert_eq!(maven_assess("[1.0,2.0)", "2.0"), VersionScope::Unaffected);
    assert_eq!(maven_assess("[1.0,2.0)", "2.0-rc1"), VersionScope::Affected);
    assert_eq!(maven_assess("[1.5,)", "1.5"), VersionScope::Affected);
    assert_eq!(maven_assess("[1.5,)", "9.9"), VersionScope::Affected);
    assert_eq!(maven_assess("[1.5,)", "1.4"), VersionScope::Unaffected);
    assert_eq!(maven_assess("(,1.0]", "1.0"), VersionScope::Affected);
    assert_eq!(maven_assess("(,1.0]", "1.0.1"), VersionScope::Unaffected);
    assert_eq!(maven_assess("(,1.0)", "0.9"), VersionScope::Affected);
    assert_eq!(maven_assess("(,1.0)", "1.0"), VersionScope::Unaffected);
    assert_eq!(maven_assess("[1.0]", "1.0.0"), VersionScope::Affected);
    assert_eq!(maven_assess("[1.0]", "1.0.1"), VersionScope::Unaffected);
    assert_eq!(maven_assess("(1.0)", "1.0"), VersionScope::Incomplete);
    assert_eq!(maven_assess("(,1.0],[1.2,)", "1.0"), VersionScope::Affected);
    assert_eq!(maven_assess("(,1.0],[1.2,)", "1.2"), VersionScope::Affected);
    assert_eq!(
        maven_assess("(,1.0],[1.2,)", "1.1"),
        VersionScope::Unaffected
    );
    assert_eq!(maven_assess("(,1.1),(1.1,)", "1.0"), VersionScope::Affected);
    assert_eq!(maven_assess("(,1.1),(1.1,)", "1.2"), VersionScope::Affected);
    assert_eq!(
        maven_assess("(,1.1),(1.1,)", "1.1"),
        VersionScope::Unaffected
    );
    assert_eq!(maven_assess("1.2.0", "1.2.0"), VersionScope::Affected);
    assert_eq!(maven_assess("1.0", "1.0.0"), VersionScope::Affected);
    assert_eq!(maven_assess("1.2.0", "1.2.1"), VersionScope::Unaffected);
    assert_eq!(maven_assess(">=1.0.0", "1.2.0"), VersionScope::Incomplete);
    assert_eq!(maven_assess("", "1.0"), VersionScope::Unaffected);
    assert_eq!(maven_assess("[1.0,2.0)", ""), VersionScope::Incomplete);
    assert_eq!(maven_assess("[1.0,2.0", "1.5"), VersionScope::Incomplete);
    assert_eq!(
        maven_assess("[1.0,2.0,3.0]", "1.5"),
        VersionScope::Incomplete
    );
    assert_eq!(maven_assess("(,)", "1.0"), VersionScope::Incomplete);
    assert_eq!(maven_assess("[]", "1.0"), VersionScope::Incomplete);
}

#[test]
fn maven_range_bounds_follow_comparable_version() {
    assert_eq!(
        maven_assess("[1.0.0.Final,2.0.0)", "1.0.0"),
        VersionScope::Affected
    );
    assert_eq!(
        maven_assess("[1.0.0.RELEASE,2.0)", "1.0.0"),
        VersionScope::Affected
    );
    assert_eq!(
        maven_assess("[1.0.0.Final,)", "1.0"),
        VersionScope::Affected
    );
    assert_eq!(
        maven_assess("[1.0.0.Final,)", "0.9"),
        VersionScope::Unaffected
    );
    assert_eq!(
        maven_assess("[1.0-cr1,2.0)", "1.0-rc1"),
        VersionScope::Affected
    );
    assert_eq!(maven_assess("[1.0-ga,2.0)", "1.0"), VersionScope::Affected);
    assert_eq!(
        maven_assess("(,2.0.0.RELEASE]", "2.0.0"),
        VersionScope::Affected
    );
    assert_eq!(
        maven_assess("(,2.0.0.RELEASE]", "2.0.1"),
        VersionScope::Unaffected
    );
    assert_eq!(
        maven_assess("[1.0.0.M1,2.0)", "1.0.0-milestone-1"),
        VersionScope::Affected
    );
    assert_eq!(
        maven_assess("(,1.1),(1.1,)", "1.0.0.0"),
        VersionScope::Affected
    );
    assert_eq!(
        maven_assess("(,1.1),(1.1,)", "1.1.0.Final"),
        VersionScope::Unaffected
    );
}

#[test]
fn maven_range_advisories_report_findings() {
    let packages = vec![LockedPackage::new(
        "maven",
        "com.google.guava:guava",
        "32.0.0",
    )];
    let advisories = vec![
        Advisory {
            aliases: Vec::new(),
            fixed: vec!["33.0".to_owned()],
            severity: "high".to_owned(),
            ..advisory(
                "maven",
                "GHSA-maven-range",
                "com.google.guava:guava",
                "[30.0,33.0)",
            )
        },
        Advisory {
            aliases: Vec::new(),
            severity: "high".to_owned(),
            ..advisory(
                "maven",
                "GHSA-maven-miss",
                "com.google.guava:guava",
                "[33.0,34.0)",
            )
        },
    ];
    let (findings, unassessed) = match_packages(&packages, &advisories);
    assert_eq!(unassessed, Vec::<Unassessed>::new());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].advisory, "GHSA-maven-range");
    assert_eq!(findings[0].version, "32.0.0");
}

#[test]
fn maven_interval_lists_use_three_valued_or() {
    let scope = "[1.0,2.0],[3.0,4.0,5.0]";
    assert_eq!(maven_assess(scope, "1.5"), VersionScope::Affected);
    assert_eq!(maven_assess(scope, "2.5"), VersionScope::Incomplete);
    assert_eq!(
        maven_assess("[1.0,2.0],[3.0,4.0]", "2.5"),
        VersionScope::Unaffected
    );
}
