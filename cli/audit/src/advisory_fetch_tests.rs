use std::path::Path;

use super::*;
use crate::vuln::parse_snapshot;

const CRATES_URL: &str = "https://osv-vulnerabilities.storage.googleapis.com/crates.io/all.zip";

fn entry(name: &str, text: &str) -> (String, Vec<u8>) {
    (name.to_owned(), text.as_bytes().to_vec())
}

fn cargo_advisory(id: &str, name: &str) -> String {
    format!(
        r#"{{"id":"{id}","modified":"2026-01-01T00:00:00Z","affected":[{{"package":{{"ecosystem":"crates.io","name":"{name}"}},"versions":["1.0.0"]}}]}}"#
    )
}

fn entries() -> Vec<(String, Vec<u8>)> {
    vec![
        entry("all/9/GHSA-demo.json", &cargo_advisory("GHSA-demo", "demo")),
        entry(
            "all/2/GHSA-other.json",
            &format!(
                "[{},{}]",
                cargo_advisory("GHSA-a", "aaa"),
                cargo_advisory("GHSA-b", "bbb")
            ),
        ),
    ]
}

fn zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut writer = dx_archive::ZipWriter::new();
    for (name, body) in entries {
        writer.add_file(name, body, 0o644).expect("add");
    }
    writer.finish().expect("zip")
}

#[test]
fn an_osv_archive_becomes_one_snapshot_the_audit_can_read() {
    let mut archive_entries = entries();
    archive_entries.push(entry("README.txt", "not json"));
    let payload = osv_records("cargo", &zip(&archive_entries)).expect("converts");
    let advisories =
        parse_snapshot(&String::from_utf8(payload).expect("utf-8")).expect("the audit reads it");
    assert_eq!(advisories.len(), 3);
    assert_eq!(advisories[0].id, "GHSA-a");
    assert_eq!(advisories[2].id, "GHSA-demo");
    assert!(
        advisories.iter().all(|found| found.set == "cargo"),
        "{advisories:?}"
    );
    assert!(matches!(
        osv_records("cargo", b"not a zip"),
        Err(FetchError::Archive { .. })
    ));
}

#[test]
fn the_snapshot_bytes_do_not_depend_on_the_archive_entry_order() {
    let forward = merge_entries("cargo", &entries()).expect("converts");
    let mut reversed = entries();
    reversed.reverse();
    assert_eq!(forward, merge_entries("cargo", &reversed).expect("converts"));
}

#[test]
fn every_broken_entry_is_reported_with_its_name() {
    for body in ["{", "", "[{\"id\":}]"] {
        let error = merge_entries("cargo", &[entry("all/1.json", body)]).expect_err("broken JSON");
        assert!(
            matches!(error, FetchError::BadEntryJson { .. }),
            "{body:?}: {error}"
        );
        assert!(error.to_string().contains("all/1.json"), "{error}");
    }
    for body in ["42", "\"text\"", "null", "true"] {
        let error = merge_entries("cargo", &[entry("all/1.json", body)]).expect_err("not one");
        assert!(
            matches!(error, FetchError::BadEntry { .. }),
            "{body:?}: {error}"
        );
        assert!(error.to_string().contains("all/1.json"), "{error}");
    }
}

#[test]
fn an_archive_without_advisories_is_refused() {
    assert_eq!(
        merge_entries("cargo", &[]),
        Err(FetchError::NoJsonEntries {
            family: "cargo".to_owned()
        })
    );
    assert_eq!(
        merge_entries("cargo", &[entry("all/1.json", "[]")]),
        Err(FetchError::NoAdvisories {
            family: "cargo".to_owned()
        })
    );
}

#[test]
fn many_files_are_fetched_by_one_bounded_parallel_curl() {
    let downloads: Vec<(String, std::path::PathBuf)> = (0..40)
        .map(|index| {
            (
                format!("https://index.crates.io/se/rd/crate{index}"),
                std::path::PathBuf::from(format!("/tmp/dx/{index}.json")),
            )
        })
        .collect();
    let plan = fetch_many_plan(&downloads, DEFAULT_LIMITS, 16).expect("plans");
    assert_eq!(plan.program, "curl");
    let position = plan.argv.iter().position(|arg| arg == "--parallel-max");
    assert_eq!(position.map(|at| plan.argv[at + 1].as_str()), Some("16"));
    assert!(plan.argv.contains(&"--parallel".to_owned()));
    assert!(plan.argv.contains(&"--max-time".to_owned()));
    assert_eq!(
        plan.argv.iter().filter(|arg| *arg == "--output").count(),
        40
    );
}

#[test]
fn one_fetch_is_bounded_and_pinned_to_https() {
    let plan = fetch_plan(CRATES_URL, Path::new("/tmp/dx/all.zip"), DEFAULT_LIMITS).expect("plans");
    assert_eq!(plan.program, "curl");
    assert_eq!(
        plan.argv,
        [
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https,file",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "30",
            "--max-time",
            "600",
            "--retry",
            "3",
            "--retry-delay",
            "5",
            "--output",
            "/tmp/dx/all.zip",
            CRATES_URL,
        ]
        .map(str::to_owned)
        .to_vec()
    );
}

#[test]
fn a_fetch_refuses_a_url_or_limit_it_cannot_hold_to() {
    for url in [
        "http://osv.dev/all.zip",
        "ftp://osv.dev/all.zip",
        "not a url",
        "",
    ] {
        assert_eq!(
            fetch_plan(url, Path::new("/tmp/dx/all.zip"), DEFAULT_LIMITS),
            Err(FetchError::BadUrl {
                url: url.to_owned()
            }),
            "{url}"
        );
    }
    for limits in [
        FetchLimits {
            connect_timeout_seconds: 0,
            ..DEFAULT_LIMITS
        },
        FetchLimits {
            max_seconds: 30,
            ..DEFAULT_LIMITS
        },
        FetchLimits {
            retry_delay_seconds: 0,
            ..DEFAULT_LIMITS
        },
    ] {
        assert_eq!(
            fetch_plan(CRATES_URL, Path::new("/tmp/dx/all.zip"), limits),
            Err(FetchError::BadLimits { limits }),
            "{limits:?}"
        );
    }
}

#[test]
fn file_urls_are_copied_without_curl() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("all.zip");
    std::fs::write(&source, b"bytes").expect("write");
    let destination = dir.path().join("copy.zip");
    let url = crate::advisory::file_url(&source).expect("url");
    fetch_many(&[(url, destination.clone())]).expect("copies");
    assert_eq!(std::fs::read(&destination).expect("read"), b"bytes");
    let missing = crate::advisory::file_url(&dir.path().join("gone.zip")).expect("url");
    assert!(matches!(
        fetch_many(&[(missing, destination)]),
        Err(FetchError::Fetch { .. })
    ));
}

#[test]
fn the_cpan_release_becomes_cpan_advisories() {
    let text = r#"{"meta":{"date":"today"},"module2dist":{},"dists":{"Mojolicious":{"advisories":[{"id":"CPANSA-Mojolicious-2018-03","affected_versions":[">=7.0,<7.58","<=1.5"],"fixed_versions":[">=7.58"],"severity":"high"}]}}}"#;
    let payload = cpan_records(text).expect("converts");
    let advisories = parse_snapshot(&String::from_utf8(payload).expect("utf-8")).expect("reads");
    assert_eq!(advisories.len(), 2);
    assert_eq!(advisories[0].set, "cpan");
    assert_eq!(advisories[0].versions, ">=7.0, <7.58");
    let (findings, _) = crate::vuln::match_packages(
        &[
            crate::vuln::LockedPackage::new("cpan", "Mojolicious", "7.57"),
            crate::vuln::LockedPackage::new("cpan", "Mojolicious", "7.58"),
            crate::vuln::LockedPackage::new("cpan", "Mojolicious", "v7.9.1"),
        ],
        &advisories,
    );
    let hit: Vec<_> = findings
        .iter()
        .map(|found| found.version.as_str())
        .collect();
    assert_eq!(hit, ["7.57", "v7.9.1"]);
    assert!(cpan_records(r#"{"dists":{}}"#).is_err());
    assert!(cpan_records("{}").is_err());
}

#[test]
fn yanked_versions_become_sorted_synthetic_advisories() {
    let yanked = vec![
        ("zeta".to_owned(), "2.0.0".to_owned()),
        ("alpha".to_owned(), "1.0.0".to_owned()),
        ("alpha".to_owned(), "1.0.0".to_owned()),
    ];
    let advisories = yanked_advisories("cargo", &yanked);
    assert_eq!(advisories.len(), 2);
    assert_eq!(advisories[0].package, "alpha");
    assert_eq!(advisories[0].kind, AdvisoryKind::Yanked);
    assert_eq!(advisories[0].versions, "=1.0.0");
    assert!(yanked_advisories("cargo", &[]).is_empty());
}

#[test]
fn a_yanked_uv_version_matches_only_the_yanked_locked_version() {
    let advisories = yanked_advisories("uv", &[("old-pkg".to_owned(), "1.0".to_owned())]);
    let (findings, _) = crate::vuln::match_packages(
        &[
            crate::vuln::LockedPackage::new("uv", "Old_Pkg", "1.0"),
            crate::vuln::LockedPackage::new("uv", "Old_Pkg", "1.1"),
        ],
        &advisories,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].version, "1.0");
    assert_eq!(findings[0].kind, AdvisoryKind::Yanked);
}
