use super::{load_advisories, load_yanked};
use dx_audit::advisory;
use dx_audit::advisory::CODE_ADVISORY_REFRESH_FAILED;
use dx_audit::vuln::LockedPackage;
use dx_update::discover::cargo;
use dx_update::discover::cargo::DEFAULT_BASE;
use std::fs;
use std::path::Path;

const TODAY: &str = "2026-01-15";

fn mirror(root: &Path, url: &str, body: &[u8]) {
    let path = root.join(url.strip_prefix("https://").expect("https source"));
    fs::create_dir_all(path.parent().expect("parent")).expect("mirror dir");
    fs::write(path, body).expect("mirror file");
}

fn base(root: &Path) -> String {
    advisory::file_url(root).expect("file url")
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
    let temp = dx_test_scratch::scratch("dx-advisory-live-").expect("temp");
    let (workspace, upstream) = (temp.path().join("ws"), temp.path().join("mirror"));
    let source = advisory::advisory_source("cargo").expect("cargo source");
    mirror(&upstream, source, &osv_zip());
    let stale = workspace.join(".dx/local/advisory/2026-01-14/cargo.json");
    fs::create_dir_all(stale.parent().expect("parent")).expect("stale dir");
    fs::write(&stale, "[]").expect("stale");
    let base = base(&upstream);
    let first =
        load_advisories(&workspace, "cargo", "cargo", TODAY, false, Some(&base)).expect("fetched");
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].package, "serde");
    assert!(
        workspace
            .join(format!(".dx/local/advisory/{TODAY}/cargo.json"))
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
    assert_eq!(refused.code(), CODE_ADVISORY_REFRESH_FAILED);
}

#[test]
fn yanked_versions_are_fetched_per_missing_package() {
    let temp = dx_test_scratch::scratch("dx-advisory-live-").expect("temp");
    let (workspace, upstream) = (temp.path().join("ws"), temp.path().join("mirror"));
    let crate_url = |name: &str| {
        format!(
            "{}/{}",
            DEFAULT_BASE,
            cargo::index_path(name).expect("index path")
        )
    };
    mirror(
        &upstream,
        &crate_url("serde"),
        b"{\"name\":\"serde\",\"vers\":\"1.0.100\",\"yanked\":true}\n{\"name\":\"serde\",\"vers\":\"1.0.101\",\"yanked\":false}\n",
    );
    let mut git = LockedPackage::new("cargo", "private-thing", "0.1.0");
    git.is_git = true;
    let packages = [
        LockedPackage::new("cargo", "serde", "1.0.100"),
        LockedPackage::new("other", "serde", "1.0.101"),
        git,
    ];
    let base = base(&upstream);
    let hits = load_yanked(
        &workspace,
        "cargo",
        "cargo",
        &packages,
        TODAY,
        false,
        Some(&base),
    )
    .expect("fetched");
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(
        (hits[0].id.as_str(), hits[0].set.as_str()),
        ("YANKED-1.0.100", "cargo")
    );
    assert_eq!(hits[0].package, "serde");
    let cached =
        fs::read_to_string(workspace.join(format!(".dx/local/advisory/{TODAY}/cargo-yanked.json")))
            .expect("cached");
    assert_eq!(cached, r#"{"serde":["1.0.100"]}"#);
    fs::remove_dir_all(&upstream).expect("drop mirror");
    let again = load_yanked(
        &workspace,
        "cargo",
        "cargo",
        &packages,
        TODAY,
        false,
        Some(&base),
    )
    .expect("reused");
    assert_eq!(again, hits);
    let more = [LockedPackage::new("cargo", "anyhow", "1.0.0")];
    let offline = load_yanked(
        &workspace,
        "cargo",
        "cargo",
        &more,
        TODAY,
        true,
        Some(&base),
    )
    .expect_err("offline cannot fill a gap");
    assert_eq!(offline.code(), "offline_required");
}
