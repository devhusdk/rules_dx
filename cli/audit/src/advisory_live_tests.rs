use super::{AdvisoryLoadError, load_advisories};
use crate::advisory;
use dx_error::{DxError, ErrorKind};
use std::fs;
use std::io;
use std::path::Path;

const TODAY: &str = "2026-01-15";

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
fn advisories_are_fetched_once_per_day_and_older_days_are_pruned() {
    let temp = dx_test_scratch::tempdir("dx-advisory-live-");
    let (workspace, upstream) = (temp.path().join("ws"), temp.path().join("mirror"));
    let source = advisory::advisory_source("cargo").expect("cargo source");
    mirror(&upstream, &source, &osv_zip());
    let stale = workspace.join(".cache/dx/advisory/2026-01-14/cargo.json");
    fs::create_dir_all(stale.parent().expect("parent")).expect("stale dir");
    fs::write(&stale, "[]").expect("stale");
    let base = advisory::file_url(&upstream).expect("file url");
    let first =
        load_advisories(&workspace, "cargo", "cargo", TODAY, false, Some(&base)).expect("fetched");
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].package, "serde");
    assert!(
        workspace
            .join(format!(".cache/dx/advisory/{TODAY}/cargo.json"))
            .is_file()
    );
    assert!(!stale.exists());
    fs::remove_dir_all(&upstream).expect("drop mirror");
    let again =
        load_advisories(&workspace, "cargo", "cargo", TODAY, false, Some(&base)).expect("reused");
    assert_eq!(again, first);
    let later = load_advisories(
        &workspace,
        "cargo",
        "cargo",
        "2026-01-16",
        true,
        Some(&base),
    )
    .expect("offline reuses the newest day");
    assert_eq!(later, first);
    let refused = load_advisories(
        &workspace,
        "cargo",
        "cargo",
        "2026-01-16",
        false,
        Some(&base),
    )
    .expect_err("a new day fetches again");
    assert!(
        matches!(refused, AdvisoryLoadError::Fetch { .. }),
        "{refused}"
    );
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
