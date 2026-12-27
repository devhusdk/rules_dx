use super::{advisory_family, parse_apt_lock, records};
use crate::advisory_fetch::FetchError;
use crate::vuln::{match_packages, parse_snapshot};
use serde_json::{Value, json};

fn lock(suites: &[&str], packages: &[(&str, &str)]) -> String {
    let entries: Vec<Value> = packages
        .iter()
        .map(|&(name, version)| json!({"arch": "amd64", "name": name, "version": version}))
        .collect();
    json!({
        "input_data": {"sources": [{"components": ["main"], "suites": suites}]},
        "packages": entries,
        "version": 2
    })
    .to_string()
}

fn cve(id: &str, priority: &str) -> Value {
    json!({
        "id": id,
        "affected": [{
            "package": {"ecosystem": "Ubuntu:22.04:LTS", "name": "glibc"},
            "ecosystem_specific": {"ubuntu_priority": priority, "binaries": [
                {"binary_name": "libc6", "binary_version": "9"}
            ]}
        }]
    })
}

fn notice(id: &str, related: &[&str], ecosystem: &str, fixed: &str) -> Value {
    json!({
        "id": id,
        "related": related,
        "affected": [{
            "package": {"ecosystem": ecosystem, "name": "glibc"},
            "ecosystem_specific": {"binaries": [
                {"binary_name": "libc6", "binary_version": fixed}
            ]}
        }]
    })
}

fn archive(bodies: &[String]) -> Vec<u8> {
    let mut writer = dx_archive::ZipWriter::new();
    for (index, body) in bodies.iter().enumerate() {
        writer
            .add_file(&format!("{index}.json"), body.as_bytes(), 0o644)
            .expect("add");
    }
    writer.finish().expect("zip")
}

fn entries(values: &[Value]) -> Vec<u8> {
    archive(&values.iter().map(Value::to_string).collect::<Vec<_>>())
}

#[test]
fn a_locked_binary_older_than_a_notice_of_its_release_is_found() {
    let mut withdrawn = notice("USN-4-1", &[], "Ubuntu:22.04:LTS", "9");
    withdrawn["withdrawn"] = json!("2026-01-01T00:00:00Z");
    let payload = records(
        "ubuntu-22.04",
        "22.04",
        &entries(&[
            notice(
                "USN-1-1",
                &["CVE-1", "UBUNTU-CVE-1", "UBUNTU-CVE-2"],
                "Ubuntu:22.04:LTS",
                "2.35-0ubuntu3.10",
            ),
            cve("UBUNTU-CVE-1", "medium"),
            cve("UBUNTU-CVE-2", "high"),
            notice("USN-2-1", &[], "Ubuntu:22.04:LTS", "2.35-0ubuntu3.8"),
            notice("USN-3-1", &[], "Ubuntu:Pro:22.04:LTS", "9"),
            withdrawn,
        ]),
    )
    .expect("records");
    let advisories =
        parse_snapshot(&String::from_utf8(payload).expect("utf-8")).expect("the audit reads it");
    let locked = parse_apt_lock(&lock(
        &["jammy"],
        &[("libc6", "2.35-0ubuntu3.9"), ("libstdc++6", "12.3.0-1")],
    ))
    .expect("lock");
    let (findings, unassessed) = match_packages(&locked, &advisories);
    assert_eq!(unassessed, []);
    let found: Vec<_> = findings
        .iter()
        .map(|finding| {
            (
                finding.advisory.as_str(),
                finding.package.as_str(),
                finding.severity.as_str(),
                finding.fixed.as_slice(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [(
            "USN-1-1",
            "libc6",
            "high",
            ["2.35-0ubuntu3.10".to_owned()].as_slice()
        )]
    );
}

#[test]
fn a_notice_may_list_its_binaries_in_one_map() {
    let with_binaries = |binaries: &Value| {
        let mut value = notice("USN-1-1", &[], "Ubuntu:22.04:LTS", "9");
        value["affected"][0]["ecosystem_specific"]["binaries"] = binaries.clone();
        records("ubuntu-22.04", "22.04", &entries(&[value]))
    };
    let payload = with_binaries(&json!([{"libc6": "2.35-2", "libc-bin": "2.35-3"}]));
    let found: Vec<_> =
        parse_snapshot(&String::from_utf8(payload.expect("records")).expect("utf-8"))
            .expect("the audit reads it")
            .into_iter()
            .map(|advisory| (advisory.package, advisory.versions))
            .collect();
    assert_eq!(
        found,
        [("libc-bin", "<2.35-3"), ("libc6", "<2.35-2")]
            .map(|(name, versions)| (name.to_owned(), versions.to_owned()))
    );
    for broken in [
        json!([{"binary_name": "libc6"}]),
        json!([{"binary_version": "9"}]),
    ] {
        assert!(matches!(
            with_binaries(&broken),
            Err(FetchError::BadEntryJson { .. })
        ));
    }
}

#[test]
fn an_archive_without_notices_or_with_a_broken_entry_is_an_error() {
    assert!(matches!(
        records(
            "ubuntu-22.04",
            "22.04",
            &entries(&[cve("UBUNTU-CVE-1", "low")])
        ),
        Err(FetchError::NoAdvisories { .. })
    ));
    assert!(matches!(
        records(
            "ubuntu-22.04",
            "22.04",
            &archive(&["{".to_owned()])
        ),
        Err(FetchError::BadEntryJson { ref name, .. }) if name == "0.json"
    ));
}

#[test]
fn the_suites_of_a_lock_name_one_release() {
    for (suites, expected) in [
        (
            &["jammy", "jammy-security", "jammy-updates"][..],
            Ok("ubuntu-22.04"),
        ),
        (&["noble"], Ok("ubuntu-24.04")),
        (&["jammy", "noble"], Err("mixes Ubuntu 22.04 and 24.04")),
        (&["plucky-updates"], Err("\"plucky-updates\"")),
        (&[], Err("names no Ubuntu suite")),
    ] {
        let text = lock(suites, &[]);
        match (advisory_family([text.as_str()]), expected) {
            (Ok(family), Ok(want)) => assert_eq!(family, want),
            (Err(error), Err(want)) => assert!(error.to_string().contains(want), "{error}"),
            (got, want) => panic!("{suites:?}: {got:?}, expected {want:?}"),
        }
    }
}

#[test]
fn a_file_that_is_no_apt_lock_is_an_error() {
    drop(parse_apt_lock("{\"packages\": []}").expect_err("no input"));
    drop(parse_apt_lock("{").expect_err("not JSON"));
}
