use crate::vuln::{
    AdvisoryKind, LockedPackage, VersionScope, canonical_severity, interval_to_scope,
    match_packages, normalize_level, parse_snapshot, project_osv_snapshot,
    range_events_to_intervals, version_affected, version_assess,
};
use osv::schema;

#[test]
fn osv_range_boundaries_project_to_native_ecosystem_scopes() {
    use osv::schema::Event::{Fixed, Introduced, LastAffected, Limit};
    for (events, lower, upper, inclusive) in [
        (vec![Introduced("0".to_owned())], None, None, false),
        (
            vec![Introduced("1.0.0".to_owned())],
            Some("1.0.0"),
            None,
            false,
        ),
        (vec![Fixed("2.0.0".to_owned())], None, Some("2.0.0"), false),
        (
            vec![LastAffected("2.0.0".to_owned())],
            None,
            Some("2.0.0"),
            true,
        ),
        (vec![Limit("2.0.0".to_owned())], None, Some("2.0.0"), false),
        (
            vec![Introduced("1.0.0".to_owned()), Limit("2.0.0".to_owned())],
            Some("1.0.0"),
            Some("2.0.0"),
            false,
        ),
        (
            vec![
                Introduced("1.0.0".to_owned()),
                LastAffected("2.0.0".to_owned()),
            ],
            Some("1.0.0"),
            Some("2.0.0"),
            true,
        ),
    ] {
        let intervals = range_events_to_intervals(&events);
        assert_eq!(
            intervals,
            vec![(
                lower.map(str::to_owned),
                upper.map(str::to_owned),
                inclusive
            )]
        );
        for set in ["cargo", "npm", "go", "maven", "nuget"] {
            let scope = interval_to_scope(
                set,
                intervals[0].0.as_ref(),
                intervals[0].1.as_ref(),
                inclusive,
            )
            .expect("scope");
            assert!(version_affected(set, &scope, "1.5.0"), "{set} {scope}");
            if upper.is_some() {
                assert_eq!(
                    version_affected(set, &scope, "2.0.0"),
                    inclusive,
                    "{set} {scope}"
                );
                assert!(!version_affected(set, &scope, "2.0.1"), "{set} {scope}");
            }
            if lower.is_some() {
                assert!(!version_affected(set, &scope, "0.9.0"), "{set} {scope}");
            }
        }
    }
    assert_eq!(
        range_events_to_intervals(&[
            Introduced("1.0.0".to_owned()),
            Introduced("2.0.0".to_owned())
        ]),
        vec![
            (Some("1.0.0".to_owned()), None, false),
            (Some("2.0.0".to_owned()), None, false)
        ]
    );
    assert!(interval_to_scope("unknown", None, None, false).is_none());
}

#[test]
fn osv_projection_skips_incomplete_packages_and_uses_severity_precedence() {
    let base = serde_json::json!({
        "id": "GHSA-demo", "modified": "2026-01-01T00:00:00Z",
        "affected": [{"package": {"ecosystem": "npm", "name": "demo"}, "versions": ["", "1.0.0", "1.0.0"]}]
    });
    for source in ["affected", "top", "ecosystem"] {
        let mut value = base.clone();
        match source {
            "affected" => {
                value["affected"][0]["severity"] =
                    serde_json::json!([{"type":"CVSS_V3","score":"high"}]);
            }
            "top" => value["severity"] = serde_json::json!([{"type":"CVSS_V3","score":"medium"}]),
            _ => {
                value["affected"][0]["ecosystem_specific"] = serde_json::json!({"severity":"low"});
            }
        }
        let vuln: schema::Vulnerability = serde_json::from_value(value).expect("OSV");
        let projected = project_osv_snapshot(&[vuln]);
        assert_eq!(projected.len(), 1);
        assert_eq!(projected[0].versions, "1.0.0");
        assert_eq!(
            projected[0].severity,
            match source {
                "affected" => "high",
                "top" => "medium",
                _ => "low",
            }
        );
    }
    for variant in ["empty-id", "missing-package", "empty-name", "no-affected"] {
        let mut value = base.clone();
        match variant {
            "empty-id" => value["id"] = serde_json::json!(" "),
            "missing-package" => {
                let _removed = value["affected"][0]
                    .as_object_mut()
                    .expect("affected")
                    .remove("package");
            }
            "empty-name" => value["affected"][0]["package"]["name"] = serde_json::json!(" "),
            _ => {
                let _removed = value.as_object_mut().expect("vuln").remove("affected");
            }
        }
        let vuln: schema::Vulnerability = serde_json::from_value(value).expect("OSV");
        assert!(project_osv_snapshot(&[vuln]).is_empty(), "{variant}");
    }
}

#[test]
fn snapshot_parses_osv_array_and_rejects_malformed() {
    let text = r#"[{"id":"GHSA-1","package":"serde","versions":">=1.0.0, <2.0.0","severity":"high","fixed":["1.5.0"],"set":"cargo"}]"#;
    let parsed = parse_snapshot(text).expect("parses");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].id, "GHSA-1");
    drop(parse_snapshot("not json").unwrap_err());
}

#[test]
fn osv_typed_cargo_projects_interval_and_matches() {
    let text = r#"[{
        "id": "GHSA-cargo-osv-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "serde", "ecosystem": "crates.io"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "1.0.0"}, {"fixed": "1.5.0"}]}],
            "database_specific": {"severity": "high"}
        }]
    }]"#;
    let parsed = parse_snapshot(text).expect("osv parses");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].id, "GHSA-cargo-osv-0001");
    assert_eq!(parsed[0].package, "serde");
    assert_eq!(parsed[0].set, "cargo");
    assert_eq!(parsed[0].versions, ">=1.0.0, <1.5.0");
    assert_eq!(parsed[0].severity, "high");
    assert_eq!(parsed[0].fixed, vec!["1.5.0".to_owned()]);
    assert!(version_affected("cargo", &parsed[0].versions, "1.2.0"));
    assert!(!version_affected("cargo", &parsed[0].versions, "1.5.0"));
}

#[test]
fn osv_explicit_versions_do_not_caret_match_fixed_release() {
    let text = r#"[{
        "id": "GHSA-qx2v-8332-m4fv",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "slab", "ecosystem": "crates.io"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0.4.10"}, {"fixed": "0.4.11"}]}],
            "versions": ["0.4.10"]
        }]
    }]"#;
    let parsed = parse_snapshot(text).expect("osv parses");
    assert!(parsed.iter().any(|entry| entry.versions == "=0.4.10"));
    assert!(
        parsed
            .iter()
            .any(|entry| entry.versions == ">=0.4.10, <0.4.11")
    );
    let any_affected = |version: &str| {
        parsed
            .iter()
            .any(|entry| version_affected("cargo", &entry.versions, version))
    };
    assert!(any_affected("0.4.10"));
    assert!(!any_affected("0.4.11"));
    assert!(!any_affected("0.4.12"));
}

#[test]
fn osv_typed_sets_project_to_native_scopes() {
    let text = r#"[{
        "id": "GHSA-npm-osv-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "react", "ecosystem": "npm"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "18.0.0"}, {"fixed": "18.3.0"}]}]
        }]
    },
    {
        "id": "GHSA-go-osv-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "github.com/google/go-cmp", "ecosystem": "Go"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "v0.5.0"}, {"fixed": "v0.7.0"}]}]
        }]
    },
    {
        "id": "GHSA-maven-osv-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "com.google.guava:guava", "ecosystem": "Maven"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "30.0"}, {"fixed": "33.0"}]}]
        }]
    },
    {
        "id": "GHSA-nuget-osv-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "Newtonsoft.Json", "ecosystem": "NuGet"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "12.0"}, {"fixed": "13.0.2"}]}]
        }]
    }]"#;
    let parsed = parse_snapshot(text).expect("osv parses");
    assert_eq!(parsed.len(), 4);
    let npm = parsed
        .iter()
        .find(|entry| entry.id == "GHSA-npm-osv-0001")
        .expect("npm");
    assert_eq!(npm.set, "npm");
    assert_eq!(npm.versions, ">=18.0.0, <18.3.0");
    assert!(version_affected("npm", &npm.versions, "18.2.0"));
    assert!(!version_affected("npm", &npm.versions, "18.3.0"));
    let go = parsed
        .iter()
        .find(|entry| entry.id == "GHSA-go-osv-0001")
        .expect("go");
    assert_eq!(go.set, "go");
    assert!(version_affected("go", &go.versions, "v0.6.0"));
    assert!(!version_affected("go", &go.versions, "v0.7.0"));
    let maven = parsed
        .iter()
        .find(|entry| entry.id == "GHSA-maven-osv-0001")
        .expect("maven");
    assert_eq!(maven.set, "maven");
    assert_eq!(maven.versions, "[30.0,33.0)");
    assert!(version_affected("maven", &maven.versions, "32.0.0"));
    assert!(!version_affected("maven", &maven.versions, "33.0"));
    let nuget = parsed
        .iter()
        .find(|entry| entry.id == "GHSA-nuget-osv-0001")
        .expect("nuget");
    assert_eq!(nuget.set, "nuget");
    assert_eq!(nuget.versions, "[12.0,13.0.2)");
    assert!(version_affected("nuget", &nuget.versions, "13.0.1"));
    assert!(!version_affected("nuget", &nuget.versions, "13.0.2"));
}

#[test]
fn a_go_advisory_for_a_terraform_provider_covers_the_locked_provider() {
    let advisories = |module: &str, fixed: &str| {
        let end = if fixed.is_empty() {
            String::new()
        } else {
            format!(r#", {{"fixed": "{fixed}"}}"#)
        };
        let text = format!(
            r#"[{{"id": "GHSA-tf", "modified": "2026-09-18T00:00:00Z", "affected": [{{
                "package": {{"name": "github.com/{module}", "ecosystem": "Go"}},
                "ranges": [{{"type": "SEMVER", "events": [{{"introduced": "0"}}{end}]}}]
            }}]}}]"#
        );
        parse_snapshot(&text).expect("osv parses")
    };
    let vault = "hashicorp/terraform-provider-vault";
    for (module, fixed, provider, version, affected) in [
        (
            vault,
            "5.5.0",
            "registry.terraform.io/hashicorp/vault",
            "5.4.0",
            true,
        ),
        (
            vault,
            "5.5.0",
            "registry.opentofu.org/HashiCorp/vault",
            "5.4.0",
            true,
        ),
        (vault, "5.5.0", "hashicorp/vault", "5.5.0", false),
        (
            vault,
            "5.5.0",
            "tf.example.com/hashicorp/vault",
            "5.4.0",
            false,
        ),
        (
            vault,
            "5.5.0",
            "registry.terraform.io/hashicorp/null",
            "3.2.4",
            false,
        ),
        (vault, "", "hashicorp/vault", "1.9.0", true),
        (vault, "", "hashicorp/vault", "2.0.0", false),
        (
            "hashicorp/terraform-provider-vault/v5",
            "5.5.0",
            "hashicorp/vault",
            "5.4.0",
            true,
        ),
        (
            "hashicorp/terraform-provider-vault/v5",
            "5.5.0",
            "hashicorp/vault",
            "4.9.0",
            false,
        ),
        (
            "hashicorp/terraform-provider-vault/v5",
            "",
            "hashicorp/vault",
            "5.9.0",
            true,
        ),
        (
            "hashicorp/terraform-provider-vault/v5",
            "",
            "hashicorp/vault",
            "6.0.0",
            false,
        ),
        (
            "hashicorp/vault",
            "5.5.0",
            "hashicorp/vault",
            "5.4.0",
            false,
        ),
    ] {
        let package = LockedPackage::new("terraform", provider, version);
        let (found, unassessed) = match_packages(&[package], &advisories(module, fixed));
        assert_eq!(
            (found.len(), unassessed.len()),
            (usize::from(affected), 0),
            "{module} {fixed:?} {provider}@{version}"
        );
    }
}

#[test]
fn osv_typed_rubygems_projects_concrete_versions_and_intervals() {
    let text = r#"[{
        "id": "GHSA-ruby-osv-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "diff-lcs", "ecosystem": "RubyGems", "purl": "pkg:gem/diff-lcs"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "1.5.1"}]}],
            "versions": ["1.4.0", "1.5.0"],
            "database_specific": {"severity": "moderate"}
        }]
    }]"#;
    let parsed = parse_snapshot(text).expect("osv parses");
    assert!(parsed.iter().all(|entry| entry.set == "ruby"));
    assert!(parsed.iter().any(|entry| entry.versions == "1.5.0"));
    assert!(parsed.iter().any(|entry| entry.versions == "<1.5.1"));
    assert_eq!(parsed[0].severity, "moderate");
    assert_eq!(parsed[0].fixed, vec!["1.5.1".to_owned()]);
    let affected = |version: &str| {
        parsed
            .iter()
            .any(|entry| version_affected("ruby", &entry.versions, version))
    };
    assert!(affected("1.5.0"));
    assert!(affected("1.4.0"));
    assert!(!affected("1.5.1"));
    assert_eq!(
        version_assess("ruby", "1.16.0-x86_64-linux", "1.16.0-x86_64-linux"),
        VersionScope::Affected,
        "a platform gem version matches itself"
    );
    assert_eq!(
        version_assess("ruby", "1.5.0", "1.5.1"),
        VersionScope::Unaffected
    );
    assert_eq!(
        version_assess("ruby", "", "1.5.0"),
        VersionScope::Unaffected
    );
    assert_eq!(
        version_assess("ruby", ">=1.0, <2.0", "1.5.0"),
        VersionScope::Affected
    );
    assert_eq!(
        version_assess("ruby", ">=2.0", "1.5.0"),
        VersionScope::Unaffected
    );
    assert_eq!(version_assess("ruby", "*", "1.5.0"), VersionScope::Affected);
}

#[test]
fn osv_typed_withdrawn_unsupported_and_git_skip() {
    let text = r#"[{
        "id": "GHSA-withdrawn-0001",
        "modified": "2026-09-18T00:00:00Z",
        "withdrawn": "2026-09-19T00:00:00Z",
        "affected": [{
            "package": {"name": "serde", "ecosystem": "crates.io"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "1.0.0"}, {"fixed": "2.0.0"}]}]
        }]
    },
    {
        "id": "GHSA-packagist-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "Cake", "ecosystem": "Bioconductor"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "1.0"}, {"fixed": "2.0"}]}]
        }]
    },
    {
        "id": "GHSA-git-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "serde", "ecosystem": "crates.io"},
            "ranges": [{"type": "GIT", "events": [{"introduced": "abc123"}, {"fixed": "def456"}]}]
        }]
    },
    {
        "id": "GHSA-explicit-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "serde", "ecosystem": "crates.io"},
            "versions": ["1.2.3", "1.2.4"]
        }]
    }]"#;
    let parsed = parse_snapshot(text).expect("osv parses");
    assert_eq!(parsed.len(), 2);
    assert!(parsed.iter().all(|entry| entry.id == "GHSA-explicit-0001"));
    assert!(parsed.iter().any(|entry| entry.versions == "=1.2.3"));
    assert!(parsed.iter().any(|entry| entry.versions == "=1.2.4"));
    assert!(version_affected("cargo", "=1.2.3", "1.2.3"));
    assert!(!version_affected("cargo", "=1.2.3", "1.2.4"));
    assert!(!version_affected("cargo", "=1.2.3", "1.3.0"));
}

#[test]
fn osv_typed_severity_unknown_fails_closed_and_last_affected_inclusive() {
    let text = r#"[{
        "id": "GHSA-cvss-0001",
        "modified": "2026-09-18T00:00:00Z",
        "severity": [{"type": "CVSS_V3", "score": "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}],
        "affected": [{
            "package": {"name": "serde", "ecosystem": "crates.io"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "1.0.0"}, {"last_affected": "1.4.0"}]}]
        }]
    },
    {
        "id": "GHSA-unbounded-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "serde", "ecosystem": "crates.io"},
            "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "2.0.0"}]}]
        }]
    }]"#;
    let parsed = parse_snapshot(text).expect("osv parses");
    assert_eq!(parsed.len(), 2);
    let cvss = parsed
        .iter()
        .find(|entry| entry.id == "GHSA-cvss-0001")
        .expect("cvss");
    assert_eq!(cvss.severity, "");
    assert_eq!(cvss.versions, ">=1.0.0, <=1.4.0");
    assert_eq!(canonical_severity(&cvss.severity), "unknown");
    assert_eq!(
        normalize_level(&canonical_severity(&cvss.severity)),
        "error"
    );
    assert!(version_affected("cargo", &cvss.versions, "1.4.0"));
    assert!(!version_affected("cargo", &cvss.versions, "1.4.1"));
    let unbounded = parsed
        .iter()
        .find(|entry| entry.id == "GHSA-unbounded-0001")
        .expect("unbounded");
    assert_eq!(unbounded.versions, "<2.0.0");
    assert!(version_affected("cargo", &unbounded.versions, "1.9.0"));
}

#[test]
fn a_github_range_without_a_fix_ends_at_its_exclusive_bound() {
    for (known, scope, newer_affected) in [
        ("< 4.0.0", ">=3.0.0, <4.0.0", false),
        ("<= 3.9.0", ">=3.0.0", true),
        ("<", ">=3.0.0", true),
    ] {
        let text = serde_json::json!([{
            "id": "GHSA-major-0001",
            "modified": "2026-09-18T00:00:00Z",
            "affected": [{
                "package": {"name": "nuxt", "ecosystem": "npm"},
                "ranges": [{"type": "SEMVER", "events": [{"introduced": "3.0.0"}]}],
                "database_specific": {"last_known_affected_version_range": known}
            }]
        }])
        .to_string();
        let parsed = parse_snapshot(&text).expect("osv parses");
        let scopes: Vec<&str> = parsed.iter().map(|entry| entry.versions.as_str()).collect();
        assert_eq!(scopes, [scope], "{known}");
        assert!(version_affected("npm", scope, "3.20.1"), "{known}");
        assert_eq!(
            version_affected("npm", scope, "4.7.1"),
            newer_affected,
            "{known}"
        );
    }
}

#[test]
fn a_packagist_repository_entry_belongs_to_packagist() {
    let text = r#"[{
        "id": "DRUPAL-CONTRIB-0001",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "drupal/token", "ecosystem": "Packagist:https://packages.drupal.org/8"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "1.5.0"}]}]
        }]
    },
    {
        "id": "GHSA-packagist-0002",
        "modified": "2026-09-18T00:00:00Z",
        "affected": [{
            "package": {"name": "a/one", "ecosystem": "Packagist"},
            "ranges": [{"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "2.0.0"}]}]
        }]
    }]"#;
    let parsed = parse_snapshot(text).expect("osv parses");
    let read: Vec<(&str, &str, &str)> = parsed
        .iter()
        .map(|entry| {
            (
                entry.set.as_str(),
                entry.package.as_str(),
                entry.versions.as_str(),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            ("packagist", "drupal/token", "<1.5.0"),
            ("packagist", "a/one", "<2.0.0"),
        ]
    );
    drop(parse_snapshot(&text.replace("Packagist:https", "Packagists:https")).unwrap_err());
}

#[test]
fn osv_typed_malformed_fails_closed() {
    drop(parse_snapshot(r#"[{"id":"GHSA-bad","affected":[]}]"#).unwrap_err());
    drop(parse_snapshot("not json").unwrap_err());
    drop(parse_snapshot("").unwrap_err());
    assert_eq!(parse_snapshot("[]").expect("empty"), Vec::new());
}

#[test]
fn each_osv_family_matches_one_advisory_from_its_snapshot() {
    for (ecosystem, set, package, introduced, fixed, hit, miss) in [
        ("Hex", "hex", "plug", "0", "1.5.1", "1.5.0", "1.5.1"),
        ("Pub", "pub", "http", "0", "0.13.3", "0.13.2", "0.13.3"),
        (
            "Packagist",
            "packagist",
            "symfony/http-kernel",
            "4.0.0",
            "4.4.50",
            "v4.4.49",
            "4.4.50",
        ),
        (
            "Hackage", "hackage", "warp", "0", "3.3.10", "3.3.9", "3.3.10",
        ),
        (
            "SwiftURL",
            "swifturl",
            "github.com/vapor/vapor",
            "0",
            "4.50.0",
            "4.49.9",
            "4.50.0",
        ),
        ("Julia", "julia", "HTTP", "0", "1.10.4", "1.10.3", "1.10.4"),
        (
            "opam",
            "opam",
            "opam-client",
            "0",
            "2.1.5~rc1",
            "2.1.4",
            "2.1.5",
        ),
        ("CRAN", "cran", "xml2", "0", "1.3-4", "1.3.3", "1.3-4"),
    ] {
        let text = format!(
            r#"[{{"id":"OSV-TEST-{set}","modified":"2026-09-18T00:00:00Z","affected":[{{"package":{{"ecosystem":"{ecosystem}","name":"{package}"}},"ranges":[{{"type":"ECOSYSTEM","events":[{{"introduced":"{introduced}"}},{{"fixed":"{fixed}"}}]}}]}}]}}]"#
        );
        let advisories = parse_snapshot(&text).unwrap_or_else(|error| panic!("{set}: {error}"));
        assert_eq!(advisories.len(), 1, "{set}");
        assert_eq!(advisories[0].set, set);
        let (findings, unassessed) = match_packages(
            &[
                LockedPackage::new(set, package, hit),
                LockedPackage::new(set, package, miss),
            ],
            &advisories,
        );
        assert!(unassessed.is_empty(), "{set}: {unassessed:?}");
        assert_eq!(findings.len(), 1, "{set}: {findings:?}");
        assert_eq!(findings[0].version, hit, "{set}");
        assert_eq!(findings[0].fixed, vec![fixed.to_owned()], "{set}");
    }
}

#[test]
fn osv_informational_marks_the_advisory_kind() {
    let entry = |informational: &str| {
        let extra = if informational.is_empty() {
            String::new()
        } else {
            format!(", \"informational\": \"{informational}\"")
        };
        format!(
            r#"[{{"id": "RUSTSEC-2024-0388", "modified": "2026-09-18T00:00:00Z",
            "affected": [{{"package": {{"name": "derivative", "ecosystem": "crates.io"}},
            "ranges": [{{"type": "SEMVER", "events": [{{"introduced": "0.0.0"}}]}}],
            "database_specific": {{"severity": "low"{extra}}}}}]}}]"#
        )
    };
    for (word, kind) in [
        ("unmaintained", AdvisoryKind::Unmaintained),
        ("unsound", AdvisoryKind::Unsound),
        ("notice", AdvisoryKind::Notice),
        ("", AdvisoryKind::Vulnerability),
    ] {
        let parsed = parse_snapshot(&entry(word)).expect("parses");
        assert_eq!(parsed[0].kind, kind, "{word}");
    }
}

#[test]
fn a_projected_snapshot_without_kind_is_a_vulnerability() {
    let text = r#"[{"id":"GHSA-1","package":"serde","versions":"*","severity":"high","fixed":[],"set":"cargo"}]"#;
    assert_eq!(
        parse_snapshot(text).expect("parses")[0].kind,
        AdvisoryKind::Vulnerability
    );
    let with_kind = r#"[{"id":"GHSA-1","package":"serde","versions":"*","severity":"high","fixed":[],"set":"cargo","kind":"unmaintained"}]"#;
    let parsed = parse_snapshot(with_kind).expect("parses");
    assert_eq!(parsed[0].kind, AdvisoryKind::Unmaintained);
}
