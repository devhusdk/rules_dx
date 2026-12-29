use super::{advisories, advisory, packages};
use crate::vuln::{
    LockedPackage, PackageSource, Unassessed, VersionScope, VulnFinding, canonical_severity,
    exact_scope, fixes_advisory, match_packages, normalize_level, package_identity, parse_snapshot,
    version_affected, version_assess,
};

#[test]
fn matching_reports_findings_with_and_without_fix() {
    let (findings, unassessed) = match_packages(&packages(), &advisories());
    assert_eq!(unassessed, Vec::<Unassessed>::new());
    assert_eq!(findings.len(), 2);
    let serde_finding = findings
        .iter()
        .find(|finding| finding.package == "serde")
        .expect("serde");
    assert_eq!(serde_finding.advisory, "GHSA-aaaa-bbbb-cccc");
    assert_eq!(serde_finding.level, "error");
    assert_eq!(serde_finding.severity, "high");
    assert_eq!(serde_finding.fixed, vec!["1.0.150".to_owned()]);
    let react_finding = findings
        .iter()
        .find(|finding| finding.package == "react")
        .expect("react");
    assert_eq!(react_finding.severity, "unknown");
    assert_eq!(react_finding.level, "error");
    assert_eq!(react_finding.fixed, Vec::<String>::new());
}

#[test]
fn one_advisory_with_overlapping_scopes_is_reported_once_with_every_fix() {
    let text = r#"[{
        "id": "GHSA-overlap-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [
            {
                "package": {"name": "serde", "ecosystem": "crates.io"},
                "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.0.150"}]}],
                "versions": ["1.0.100"]
            },
            {
                "package": {"name": "serde", "ecosystem": "crates.io"},
                "ranges": [{"type": "SEMVER", "events": [{"introduced": "1.0.0"}, {"fixed": "1.1.0"}]}]
            }
        ]
    }]"#;
    let found = parse_snapshot(text).expect("osv parses");
    let locked = [
        LockedPackage::new("cargo", "serde", "1.0.100"),
        LockedPackage::new("cargo", "serde", "1.0.120"),
    ];
    let (findings, _) = match_packages(&locked, &found);
    let read: Vec<(&str, Vec<&str>)> = findings
        .iter()
        .map(|finding| {
            let fixed = finding.fixed.iter().map(String::as_str).collect();
            (finding.version.as_str(), fixed)
        })
        .collect();
    assert_eq!(
        read,
        [
            ("1.0.100", vec!["1.0.150", "1.1.0"]),
            ("1.0.120", vec!["1.0.150", "1.1.0"]),
        ]
    );
}

#[test]
fn lock_and_image_severities_share_one_level_with_unscored_failing() {
    let table = [
        ("critical", "error"),
        ("CRITICAL", "error"),
        ("high", "error"),
        ("HIGH", "error"),
        ("medium", "warning"),
        ("MEDIUM", "warning"),
        ("moderate", "warning"),
        ("low", "info"),
        ("LOW", "info"),
        (" low ", "info"),
        ("", "error"),
        ("unknown", "error"),
        ("UNKNOWN", "error"),
        ("bogus", "error"),
    ];
    let levels: Vec<(&str, &str)> = table
        .iter()
        .map(|&(severity, _)| (severity, normalize_level(severity)))
        .collect();
    assert_eq!(levels, table);
    assert_eq!(canonical_severity(""), "unknown");
    assert_eq!(canonical_severity("  "), "unknown");
    assert_eq!(canonical_severity(" high "), "high");
}

#[test]
fn version_matching_uses_semver_for_cargo_npm_go_and_ranges_for_maven_nuget() {
    assert!(version_affected("cargo", ">=1.0.0, <2.0.0", "1.5.0"));
    assert!(!version_affected("cargo", ">=1.0.0, <2.0.0", "2.0.0"));
    assert!(version_affected("npm", "^18.0.0", "18.2.0"));
    assert!(version_affected("go", ">=1.0.0, <2.0.0", "1.5.0"));
    assert!(version_affected("maven", "1.2.0", "1.2.0"));
    assert!(version_affected("maven", "1.0", "1.0.0"));
    assert!(version_affected("maven", "[1.0,2.0)", "1.5.0"));
    assert!(!version_affected("maven", "[1.0,2.0)", "2.0.0"));
    assert!(version_affected("maven", "(,1.0]", "1.0.0"));
    assert!(!version_affected("maven", "(,1.0]", "1.0.1"));
    assert!(version_affected("maven", "[1.0]", "1.0.0"));
    assert!(!version_affected("maven", ">=1.0.0", "1.2.0"));
    assert!(version_affected("nuget", "1.2.3", "1.2.3"));
    assert!(version_affected("nuget", "1.0", "1.0.0"));
    assert!(!version_affected("nuget", "1.0", "1.5.0"));
    assert!(version_affected("nuget", "[1.0,2.0)", "1.5.0"));
    assert!(!version_affected("nuget", "[1.0,2.0)", "2.0.0"));
    assert!(version_affected("nuget", "(,1.0]", "1.0.0"));
    assert!(!version_affected("nuget", "(,1.0]", "1.0.1"));
    assert!(version_affected("nuget", "[1.0]", "1.0.0"));
    assert!(!version_affected("nuget", ">=1.0.0", "1.2.0"));
    assert!(!version_affected("nuget", "", "1.0.0"));
}

#[test]
fn git_and_private_packages_are_incomplete_never_clean() {
    let pkgs = vec![
        LockedPackage {
            source: PackageSource::Git("https://example.com/dep.git".to_owned()),
            ..LockedPackage::new("cargo", "git-dep", "abc123")
        },
        LockedPackage {
            source: PackageSource::PrivateRegistry("https://example.com/simple".to_owned()),
            ..LockedPackage::new("npm", "internal", "0.1.0")
        },
        LockedPackage {
            source: PackageSource::Git("https://example.com/dep.git".to_owned()),
            ..LockedPackage::new("nuget", "git-nuget-dep", "1.0.0")
        },
        LockedPackage {
            source: PackageSource::PrivateRegistry("https://example.com/simple".to_owned()),
            ..LockedPackage::new("maven", "private-maven", "2.0.0")
        },
    ];
    let (findings, unassessed) = match_packages(&pkgs, &advisories());
    assert_eq!(findings, Vec::<VulnFinding>::new());
    let reasons: Vec<(&str, String)> = unassessed
        .iter()
        .map(|item| (item.package.as_str(), item.reason.to_string()))
        .collect();
    let git = "comes from the Git repository https://example.com#fa139a0ca90f80656331d419576b6199"
        .to_owned();
    let private =
        "comes from the private registry https://example.com#c556aac0297d8ab9a3d32deb48d2d881"
            .to_owned();
    assert_eq!(
        reasons,
        [
            ("git-dep", git.clone()),
            ("private-maven", private.clone()),
            ("internal", private),
            ("git-nuget-dep", git),
        ]
    );
}

#[test]
fn a_query_tells_sources_apart_only_without_a_pinned_content() {
    let reason = |query: &str, revision: Option<&str>| {
        let package = LockedPackage {
            revision: revision.map(str::to_owned),
            source: PackageSource::Url(format!("https://files.example.com/x.zip?{query}")),
            ..LockedPackage::new("uv", "x", "1.0")
        };
        let (_, unassessed) = match_packages(&[package], &[]);
        let text = unassessed[0].to_string();
        assert!(!text.contains("made-up"), "{text}");
        text
    };
    let commit = "4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e";
    for (revision, is_pinned) in [
        (None, false),
        (Some("main"), false),
        (Some(commit), true),
        (Some("sha256:aa"), true),
        (Some("sha512-aa"), true),
    ] {
        let is_same = reason("repo=made-up-a", revision) == reason("repo=made-up-b", revision);
        assert_eq!(is_same, is_pinned, "{revision:?}");
    }
}

#[test]
fn advisories_match_only_their_own_set_and_package() {
    let pkgs = vec![
        LockedPackage::new("npm", "foo", "1.0.0"),
        LockedPackage::new("cargo", "foo", "1.0.0"),
        LockedPackage::new("cargo", "bar", "3.0.0"),
    ];
    let advisories = vec![
        advisory("npm", "NPM-2", "foo", "^1.0.0"),
        advisory("cargo", "CARGO-1", "foo", ">=1.0.0, <2.0.0"),
        advisory("cargo", "", "foo", ">=1.0.0, <2.0.0"),
        advisory("cargo", "CARGO-2", "bar", "<2.0.0"),
        advisory("npm", "NPM-1", "foo", "^1.0.0"),
        advisory("cargo", "CARGO-3", "Foo", ">=1.0.0, <2.0.0"),
    ];
    let (findings, unassessed) = match_packages(&pkgs, &advisories);
    assert_eq!(unassessed, Vec::<Unassessed>::new());
    let hits: Vec<(&str, &str, &str)> = findings
        .iter()
        .map(|finding| {
            (
                finding.set.as_str(),
                finding.package.as_str(),
                finding.advisory.as_str(),
            )
        })
        .collect();
    assert_eq!(
        hits,
        vec![
            ("cargo", "foo", "CARGO-1"),
            ("npm", "foo", "NPM-1"),
            ("npm", "foo", "NPM-2"),
        ]
    );
}

#[test]
fn clean_package_with_no_matching_advisory_is_clean() {
    let pkgs = vec![LockedPackage::new("cargo", "clean", "9.9.9")];
    let (findings, unassessed) = match_packages(&pkgs, &advisories());
    assert_eq!(findings, Vec::<VulnFinding>::new());
    assert_eq!(unassessed, Vec::<Unassessed>::new());
}

#[test]
fn exact_scope_round_trips_for_every_set() {
    for (set, version) in [
        ("cargo", "1.2.3"),
        ("cargo", "1.2.3+build.5"),
        ("go", "v3.2.0"),
        ("go", "v3.2.0+incompatible"),
        ("npm", "4.17.1"),
        ("nuget", "13.0.1"),
        ("maven", "1.0"),
        ("ruby", "7.0.1"),
        ("uv", "2.1.0"),
        ("hex", "1.2.3"),
        ("packagist", "1.2.3"),
        ("hackage", "1.2.3"),
        ("cpan", "1.23"),
        ("composer", "1.2.3"),
        ("cabal", "1.2.3"),
        ("swiftpm", "1.2.3"),
        ("julia", ""),
        ("uv", ""),
        ("other", "abc-1"),
    ] {
        let scope = exact_scope(set, version);
        assert_eq!(
            version_assess(set, &scope, version),
            VersionScope::Affected,
            "{set} {version} scope {scope}"
        );
    }
}

#[test]
fn an_update_fixes_an_advisory_that_affects_only_the_current_version() {
    let advisories = [
        advisory("cargo", "RUSTSEC-1", "serde", "<1.0.200"),
        advisory("cargo", "", "slab", "<9.0.0"),
    ];
    assert!(fixes_advisory(&advisories, "serde", "1.0.100", "1.0.200"));
    assert!(!fixes_advisory(&advisories, "serde", "1.0.100", "1.0.150"));
    assert!(!fixes_advisory(&advisories, "serde", "1.0.200", "1.0.201"));
    assert!(!fixes_advisory(&advisories, "slab", "1.0.0", "9.0.0"));
    assert!(!fixes_advisory(&advisories, "tokio", "1.0.0", "2.0.0"));
}

#[test]
fn every_nuget_set_reads_package_names_in_either_case() {
    for set in ["nuget", "nuget-tools"] {
        assert_eq!(package_identity(set, "Serilog"), "serilog", "{set}");
    }
    assert_eq!(package_identity("cargo", "Serilog"), "Serilog");
}
