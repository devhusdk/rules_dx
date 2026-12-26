use super::load_yanked;
use crate::AuditError;
use dx_audit::advisory;
use dx_audit::vuln::{LockedPackage, PackageSource};
use dx_error::code::ErrorCode;
use dx_update::discover::cargo;
use dx_update::discover::cargo::DEFAULT_BASE;
use std::fs;
use std::path::Path;

const TODAY: &str = "2026-01-15";

fn mirror(root: &Path, url: &str, body: &[u8]) {
    let path = root.join(url.strip_prefix("https://").expect("https source"));
    dx_testing::write(&path, body);
}

fn base(root: &Path) -> String {
    advisory::file_url(root).expect("file url")
}

#[test]
fn yanked_versions_are_fetched_per_missing_package() {
    let temp = dx_test_scratch::tempdir("dx-advisory-live-");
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
    git.source = PackageSource::Git("https://example.com/private-thing".to_owned());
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
        fs::read_to_string(workspace.join(format!(".cache/dx/advisory/{TODAY}/cargo-yanked.json")))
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
    assert_eq!(AuditError::from(offline).code(), ErrorCode::OfflineRequired);
}
