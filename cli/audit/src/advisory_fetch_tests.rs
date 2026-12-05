use super::*;
use crate::advisory;
use crate::vuln;
use crate::vuln::LockedPackage;
use crate::vuln::parse_snapshot;
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;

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
        Err(FetchError::Archive {
            family: _family,
            detail: _detail
        })
    ));
}

#[test]
fn the_snapshot_bytes_do_not_depend_on_the_archive_entry_order() {
    let forward = merge_entries("cargo", &entries()).expect("converts");
    let mut reversed = entries();
    reversed.reverse();
    assert_eq!(
        forward,
        merge_entries("cargo", &reversed).expect("converts")
    );
}

#[test]
fn every_broken_entry_is_reported_with_its_name() {
    for body in ["{", "", "[{\"id\":}]"] {
        let error = merge_entries("cargo", &[entry("all/1.json", body)]).expect_err("broken JSON");
        assert!(
            matches!(
                error,
                FetchError::BadEntryJson {
                    family: _,
                    name: _,
                    detail: _
                }
            ),
            "{body:?}: {error}"
        );
        assert!(error.to_string().contains("all/1.json"), "{error}");
    }
    for body in ["42", "\"text\"", "null", "true"] {
        let error = merge_entries("cargo", &[entry("all/1.json", body)]).expect_err("not one");
        assert!(
            matches!(
                error,
                FetchError::BadEntry {
                    family: _,
                    name: _,
                    detail: _
                }
            ),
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
fn a_fetch_refuses_a_url_or_limit_it_cannot_hold_to() {
    let target = |url: &str| vec![(url.to_owned(), PathBuf::from("/tmp/dx/all.zip"))];
    for url in [
        "http://osv.dev/all.zip",
        "ftp://osv.dev/all.zip",
        "not a url",
        "",
    ] {
        assert_eq!(
            check_fetch(&target(url), DEFAULT_LIMITS),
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
            stall_timeout_seconds: 0,
            ..DEFAULT_LIMITS
        },
        FetchLimits {
            retry_delay_seconds: 0,
            ..DEFAULT_LIMITS
        },
    ] {
        assert_eq!(
            check_fetch(&target(CRATES_URL), limits),
            Err(FetchError::BadLimits { limits }),
            "{limits:?}"
        );
    }
    assert_eq!(check_fetch(&target(CRATES_URL), DEFAULT_LIMITS), Ok(()));
}

#[test]
fn a_refused_url_stops_the_whole_batch_before_any_transfer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("all.zip");
    fs::write(&source, b"bytes").expect("write");
    let copy = dir.path().join("copy.zip");
    let url = advisory::file_url(&source).expect("url");
    let result = fetch_many(&[
        (url, copy.clone()),
        ("http://osv.dev/all.zip".to_owned(), dir.path().join("x")),
    ]);
    assert!(matches!(result, Err(FetchError::BadUrl { url: _url })));
    assert!(!copy.exists());
}

#[test]
fn an_unreachable_host_is_reported_with_its_url() {
    let dir = tempfile::tempdir().expect("tempdir");
    let limits = FetchLimits {
        connect_timeout_seconds: 1,
        stall_timeout_seconds: 1,
        retries: 0,
        retry_delay_seconds: 1,
    };
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port();
    let url = format!("https://127.0.0.1:{port}/all.zip");
    let result = fetch_many_with(&[(url.clone(), dir.path().join("all.zip"))], limits, 4);
    match result {
        Err(FetchError::Fetch {
            url: failed,
            detail: _detail,
        }) => assert_eq!(failed, url),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn file_urls_are_copied_without_a_transfer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("all.zip");
    fs::write(&source, b"bytes").expect("write");
    let destination = dir.path().join("copy.zip");
    let url = advisory::file_url(&source).expect("url");
    fetch_many(&[(url, destination.clone())]).expect("copies");
    assert_eq!(fs::read(&destination).expect("read"), b"bytes");
    let missing = advisory::file_url(&dir.path().join("gone.zip")).expect("url");
    assert!(matches!(
        fetch_many(&[(missing, destination)]),
        Err(FetchError::Fetch {
            url: _url,
            detail: _detail
        })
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
    let (findings, _) = vuln::match_packages(
        &[
            LockedPackage::new("cpan", "Mojolicious", "7.57"),
            LockedPackage::new("cpan", "Mojolicious", "7.58"),
            LockedPackage::new("cpan", "Mojolicious", "v7.9.1"),
        ],
        &advisories,
    );
    let hit: Vec<_> = findings
        .iter()
        .map(|found| found.version.as_str())
        .collect();
    assert_eq!(hit, ["7.57", "v7.9.1"]);
    drop(cpan_records(r#"{"dists":{}}"#).unwrap_err());
    drop(cpan_records("{}").unwrap_err());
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
    assert_eq!(
        yanked_advisories("cargo", &[]),
        [] as [vuln::vuln_types::Advisory; 0]
    );
}

#[test]
fn a_yanked_uv_version_matches_only_the_yanked_locked_version() {
    let advisories = yanked_advisories("uv", &[("old-pkg".to_owned(), "1.0".to_owned())]);
    let (findings, _) = vuln::match_packages(
        &[
            LockedPackage::new("uv", "Old_Pkg", "1.0"),
            LockedPackage::new("uv", "Old_Pkg", "1.1"),
        ],
        &advisories,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].version, "1.0");
    assert_eq!(findings[0].kind, AdvisoryKind::Yanked);
}
