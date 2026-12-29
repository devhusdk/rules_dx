use super::{advisory, exception};
use crate::exception::RiskException;
use crate::locks;
use crate::vuln::{
    Advisory, LockedPackage, Unassessed, UnassessedReason, VersionScope, VulnFinding,
    apply_exceptions, match_packages, parse_snapshot, version_assess,
};

fn ruby_osv(events: &str) -> Vec<Advisory> {
    let text = format!(
        r#"[{{
        "id": "GHSA-ruby-range-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{{
            "package": {{"name": "nokogiri", "ecosystem": "RubyGems"}},
            "ranges": [{{"type": "ECOSYSTEM", "events": {events}}}]
        }}]
    }}]"#
    );
    parse_snapshot(&text).expect("osv parses")
}

fn ruby_lock(spec: &str) -> Vec<LockedPackage> {
    let text = format!("GEM\n  remote: https://rubygems.org/\n  specs:\n    {spec}\n");
    locks::parse_gemfile_lock(&text).expect("lock parses")
}

fn ruby_hits(events: &str, spec: &str) -> (usize, usize) {
    let (findings, unassessed) = match_packages(&ruby_lock(spec), &ruby_osv(events));
    (findings.len(), unassessed.len())
}

#[test]
fn ruby_four_component_version_matches_range_end_to_end() {
    let events = r#"[{"introduced": "2.0.0"}, {"fixed": "2.2.8.2"}]"#;
    assert_eq!(ruby_hits(events, "nokogiri (2.2.8.1)"), (1, 0));
    assert_eq!(ruby_hits(events, "nokogiri (2.2.8.2)"), (0, 0));
    assert_eq!(ruby_hits(events, "nokogiri (1.9.9.9)"), (0, 0));
    assert_eq!(ruby_hits(events, "nokogiri (2.0.0)"), (1, 0));
}

#[test]
fn ruby_platform_gem_matches_upstream_range_and_keeps_platform() {
    let events = r#"[{"introduced": "1.16.0"}, {"fixed": "1.16.9"}]"#;
    let (findings, unassessed) = match_packages(
        &ruby_lock("nokogiri (1.16.8-x86_64-linux)"),
        &ruby_osv(events),
    );
    assert_eq!(unassessed, Vec::<Unassessed>::new());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].version, "1.16.8-x86_64-linux");
    let fixed = ruby_lock("nokogiri (1.16.9-x86_64-linux)");
    assert_eq!(
        match_packages(&fixed, &ruby_osv(events)).0,
        Vec::<VulnFinding>::new()
    );
    let java = ruby_lock("nokogiri (1.16.8-java)");
    assert_eq!(match_packages(&java, &ruby_osv(events)).0.len(), 1);
}

#[test]
fn ruby_prerelease_and_bounds() {
    let fixed = r#"[{"introduced": "0"}, {"fixed": "3.0.0"}]"#;
    assert_eq!(ruby_hits(fixed, "nokogiri (3.0.0.pre.1)"), (1, 0));
    assert_eq!(ruby_hits(fixed, "nokogiri (3.0.0)"), (0, 0));
    assert_eq!(ruby_hits(fixed, "nokogiri (3.0.0.0)"), (0, 0));
    let last = r#"[{"introduced": "1.0.0"}, {"last_affected": "1.5.0"}]"#;
    assert_eq!(ruby_hits(last, "nokogiri (1.5.0)"), (1, 0));
    assert_eq!(ruby_hits(last, "nokogiri (1.5.0.1)"), (0, 0));
    assert_eq!(ruby_hits(last, "nokogiri (1.0.0.rc1)"), (0, 0));
    let disjoint = r#"[{"introduced": "1.0.0"}, {"fixed": "1.2.0"}, {"introduced": "2.0.0"}, {"fixed": "2.1.0"}]"#;
    assert_eq!(ruby_hits(disjoint, "nokogiri (1.1.0)"), (1, 0));
    assert_eq!(ruby_hits(disjoint, "nokogiri (1.5.0)"), (0, 0));
    assert_eq!(ruby_hits(disjoint, "nokogiri (2.0.5)"), (1, 0));
}

#[test]
fn ruby_unsupported_syntax_is_incomplete_not_clean() {
    let bad_scope = vec![Advisory {
        aliases: Vec::new(),
        severity: "high".to_owned(),
        ..advisory("ruby", "GHSA-ruby-bad", "nokogiri", ">=1.0, <banana")
    }];
    let (findings, unassessed) = match_packages(&ruby_lock("nokogiri (1.5.0)"), &bad_scope);
    assert_eq!(findings, Vec::<VulnFinding>::new());
    assert_eq!(unassessed.len(), 1);
    assert_eq!(unassessed[0].reason, UnassessedReason::VersionSyntax);
    let events = r#"[{"introduced": "1.0.0"}, {"fixed": "2.0.0"}]"#;
    assert_eq!(ruby_hits(events, "nokogiri (1.x.@)"), (0, 1));
    let mut odd = ruby_lock("nokogiri (1.5.0)");
    odd[0].version = "not a version".to_owned();
    let (findings_2, unassessed_2) = match_packages(&odd, &ruby_osv(events));
    assert_eq!(findings_2, Vec::<VulnFinding>::new());
    assert_eq!(unassessed_2.len(), 1);
}

#[test]
fn ruby_requirement_operators() {
    assert_eq!(
        version_assess("ruby", "~> 2.2.8", "2.2.9"),
        VersionScope::Affected
    );
    assert_eq!(
        version_assess("ruby", "~> 2.2.8", "2.3.0"),
        VersionScope::Unaffected
    );
    assert_eq!(
        version_assess("ruby", "~> 2.2", "2.9.1"),
        VersionScope::Affected
    );
    assert_eq!(
        version_assess("ruby", "!= 1.0, >= 0.5", "1.1"),
        VersionScope::Affected
    );
    assert_eq!(
        version_assess("ruby", "!= 1.0", "1.0.0"),
        VersionScope::Unaffected
    );
    assert_eq!(
        version_assess("ruby", "> 1.0", "1.0.0.1"),
        VersionScope::Affected
    );
    assert_eq!(
        version_assess("ruby", "> 1.0", "1.0"),
        VersionScope::Unaffected
    );
    assert_eq!(
        version_assess("ruby", "= 2.2.8.1", "2.2.8.1-x86_64-linux"),
        VersionScope::Affected
    );
    assert_eq!(
        version_assess("ruby", "2.2.8.1", "2.2.8.1"),
        VersionScope::Affected
    );
    assert_eq!(
        version_assess("ruby", "2.2.8.1", "2.2.8.2"),
        VersionScope::Unaffected
    );
    assert_eq!(
        version_assess("ruby", "1.2.3-beta", "1.2.3.pre.beta"),
        VersionScope::Affected
    );
}

#[test]
fn ruby_scoped_exceptions_cover_platform_findings() {
    let events = r#"[{"introduced": "1.16.0"}, {"fixed": "1.16.9"}]"#;
    let (findings, _) = match_packages(
        &ruby_lock("nokogiri (1.16.8-x86_64-linux)"),
        &ruby_osv(events),
    );
    let exception = |versions: &str| RiskException {
        expires: "2099-01-01".to_owned(),
        line: 0,
        reason: "accepted".to_owned(),
        ..exception("ruby", "GHSA-ruby-range-0001", "nokogiri", versions)
    };
    for covering in [">= 1.16.0, < 1.16.9", "1.16.8", "1.16.8-x86_64-linux"] {
        let (left, problems) = apply_exceptions(&findings, &[exception(covering)], "2026-10-22");
        assert!(left.is_empty(), "{covering}");
        assert!(problems.is_empty(), "{covering}");
    }
    let (left, _) = apply_exceptions(&findings, &[exception("< 1.16.0")], "2026-10-22");
    assert_eq!(left.len(), 1);
    let (left_3, _) = apply_exceptions(&findings, &[exception("<banana")], "2026-10-22");
    assert_eq!(left_3.len(), 1);
}
