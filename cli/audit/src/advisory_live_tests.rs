use super::{AdvisoryLoadError, load_advisories, refresh};
use crate::advisory;
use crate::advisory_fetch::{Reply, reply};
use core::cell::RefCell;
use dx_error::{DxError, ErrorKind};
use std::fs;
use std::io;
use std::path::Path;

fn mirror(root: &Path, url: &str, body: &[u8]) {
    let path = root.join(url.strip_prefix("https://").expect("https source"));
    dx_testing::write(&path, body);
}

fn osv_zip() -> Vec<u8> {
    let entry = r#"{"id":"RUSTSEC-2020-0001","modified":"2020-01-01T00:00:00Z","affected":[{"package":{"ecosystem":"crates.io","name":"serde"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.0.200"}]}]}]}"#;
    let mut writer = dx_archive::ZipWriter::new();
    writer
        .add_file("RUSTSEC-2020-0001.json", entry.as_bytes(), 0o644)
        .expect("add");
    writer.finish().expect("zip")
}

#[test]
fn every_online_load_asks_the_source_and_offline_reads_the_disk() {
    let temp = dx_test_scratch::tempdir("dx-advisory-live-");
    let (workspace, upstream) = (temp.path().join("ws"), temp.path().join("mirror"));
    let source = advisory::advisory_source("cargo").expect("cargo source");
    mirror(&upstream, &source, &osv_zip());
    let base = advisory::file_url(&upstream).expect("file url");
    let first = load_advisories(&workspace, "cargo", "cargo", false, Some(&base)).expect("fetched");
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].package, "serde");
    fs::remove_dir_all(&upstream).expect("drop mirror");
    let offline = load_advisories(&workspace, "cargo", "cargo", true, Some(&base)).expect("disk");
    assert_eq!(offline, first);
    let refused = load_advisories(&workspace, "cargo", "cargo", false, Some(&base))
        .expect_err("online never trusts the disk on its own");
    assert!(
        matches!(refused, AdvisoryLoadError::Fetch { .. }),
        "{refused}"
    );
}

#[test]
fn a_cached_copy_is_reused_only_while_its_etag_and_bytes_match() {
    let temp = dx_test_scratch::tempdir("dx-advisory-live-");
    let path = temp.path().join("cargo.json");
    let sent = RefCell::new(Vec::new());
    let serve = |tag: &'static str| {
        let sent = &sent;
        move |etag: Option<&str>| {
            sent.borrow_mut().push(etag.map(str::to_owned));
            reply(
                if etag == Some(tag) { 304 } else { 200 },
                etag.is_some(),
                Some(tag.to_owned()),
                osv_zip(),
            )
        }
    };
    refresh(&path, "cargo", &serve("one")).expect("first download");
    let records = fs::read(&path).expect("records");
    refresh(&path, "cargo", &serve("one")).expect("unchanged");
    refresh(&path, "cargo", &serve("two")).expect("changed");
    dx_test_scratch::write_file(temp.path(), "cargo.json", "[]");
    refresh(&path, "cargo", &serve("two")).expect("edited copy is replaced");
    assert_eq!(fs::read(&path).expect("records"), records);
    assert_eq!(
        *sent.borrow(),
        [None, Some("one".to_owned()), Some("one".to_owned()), None]
    );
}

#[test]
fn a_reply_is_unchanged_only_when_the_request_was_conditional() {
    assert_eq!(reply(304, true, None, Vec::new()), Ok(Reply::Unchanged));
    drop(reply(304, false, None, Vec::new()).expect_err("nothing to reuse"));
    drop(reply(404, true, None, Vec::new()).expect_err("an error status"));
}

#[test]
fn a_load_error_keeps_the_kind_of_its_cause() {
    let set = || "cargo".to_owned();
    let read = |kind: io::ErrorKind| AdvisoryLoadError::Read {
        rel: "cargo.json".to_owned(),
        error: io::Error::from(kind),
    };
    let cases = [
        (read(io::ErrorKind::PermissionDenied), ErrorKind::Infra),
        (read(io::ErrorKind::NotFound), ErrorKind::Failure),
        (
            AdvisoryLoadError::Fetch {
                set: set(),
                family: set(),
                detail: "offline".to_owned(),
            },
            ErrorKind::Infra,
        ),
        (
            AdvisoryLoadError::OfflineRequired {
                set: set(),
                detail: "none".to_owned(),
            },
            ErrorKind::Infra,
        ),
        (
            AdvisoryLoadError::Parse {
                set: set(),
                detail: "bad".to_owned(),
            },
            ErrorKind::Failure,
        ),
        (
            AdvisoryLoadError::Unsupported { set: set() },
            ErrorKind::Failure,
        ),
        (
            AdvisoryLoadError::Utf8 {
                set: set(),
                rel: "cargo.json".to_owned(),
            },
            ErrorKind::Failure,
        ),
    ];
    for (error, kind) in cases {
        assert_eq!(DxError::from(&error).kind(), kind, "{error:?}");
    }
}
