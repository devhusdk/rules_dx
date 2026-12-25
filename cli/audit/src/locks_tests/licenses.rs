use crate::locks::{
    LicensedPackage, cargo_cached_license, cargo_env_license, cargo_manifest_license,
    inventory_licenses, inventory_text_present, npm_licenses, parse_package_lock, unknown_licenses,
};
use crate::vuln::LockedPackage;
use core::slice;

#[test]
fn cargo_env_license_reads_the_resolved_crate_license() {
    let env = "CARGO_PKG_VERSION=1.0.229\nCARGO_PKG_VERSION_MAJOR=1\nCARGO_PKG_NAME=serde\nCARGO_PKG_LICENSE=MIT OR Apache-2.0\nCARGO_PKG_LICENSE_FILE=\n";
    assert_eq!(
        cargo_env_license(env),
        Some((
            ("serde".to_owned(), "1.0.229".to_owned()),
            "MIT OR Apache-2.0".to_owned()
        ))
    );
    let file_only = "CARGO_PKG_NAME=ring\nCARGO_PKG_VERSION=0.17.0\nCARGO_PKG_LICENSE=\nCARGO_PKG_LICENSE_FILE=LICENSE\n";
    assert_eq!(cargo_env_license(file_only), None);
    assert_eq!(cargo_env_license("CARGO_PKG_LICENSE=MIT\n"), None);
}

#[test]
fn cargo_cached_license_reads_the_crate_manifest() {
    let cache = dx_test_scratch::tempdir("dx-audit-");
    let mut tar = dx_archive::TarWriter::new();
    tar.add_file("serde-1.0.100/LICENSE-MIT", b"words", 0o644)
        .expect("license");
    tar.add_file(
        "serde-1.0.100/Cargo.toml",
        b"[package]\nname = \"serde\"\nlicense = \"MIT OR Apache-2.0\"\n",
        0o644,
    )
    .expect("manifest");
    let checksum = "ab12";
    let dir = cache
        .path()
        .join("content_addressable")
        .join("sha256")
        .join(checksum);
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("file"), tar.finish().expect("tar")).expect("archive");
    let caches = [cache.path().join("absent"), cache.path().to_path_buf()];
    assert_eq!(
        cargo_cached_license(&caches, checksum, "serde", "1.0.100").as_deref(),
        Some("MIT OR Apache-2.0")
    );
    assert_eq!(
        cargo_cached_license(&caches, checksum, "serde", "1.0.101"),
        None
    );
    assert_eq!(
        cargo_cached_license(&caches, "cd34", "serde", "1.0.100"),
        None
    );
}

#[test]
fn unknown_licenses_mark_all_unknown() {
    let packages = [LockedPackage {
        name: "react".to_owned(),
        version: "18.2.0".to_owned(),
        set: "npm".to_owned(),
        is_git: false,
        is_private: false,
        location: None,
        platform: None,
    }];
    let licensed = unknown_licenses(&packages, "npm");
    assert_eq!(licensed[0].license, "UNKNOWN");
}

#[test]
fn npm_licenses_read_package_lock_fields_or_unknown() {
    let text = r#"{"name":"root","lockfileVersion":3,"packages":{"":{"name":"root"},"node_modules/react":{"version":"18.2.0","license":"MIT"},"node_modules/@scope/pkg":{"version":"1.0.0","license":"Apache-2.0"},"node_modules/nolicense":{"version":"2.0.0"}}}"#;
    let packages = parse_package_lock(text).expect("locks");
    let licensed = npm_licenses(text, &packages);
    let react = licensed
        .iter()
        .find(|entry| entry.name == "react")
        .expect("react");
    assert_eq!(react.license, "MIT");
    let scoped = licensed
        .iter()
        .find(|entry| entry.name == "@scope/pkg")
        .expect("scoped");
    assert_eq!(scoped.license, "Apache-2.0");
    let missing = licensed
        .iter()
        .find(|entry| entry.name == "nolicense")
        .expect("unlicensed");
    assert_eq!(missing.license, "UNKNOWN");
}

#[test]
fn license_extractors_skip_malformed_entries_without_inventing_ids() {
    let text = r#"{"packages":{"node_modules/str":"1.0.0","node_modules/nov":{"license":"MIT"},"node_modules/nolic":{"version":"1.0.0","license":" "}},"dependencies":{"  ":{"version":"1.0.0"},"obj":"1.0.0","nover":{"license":"MIT"},"nolic":{"version":"1.0.0","license":""}}}"#;
    let licensed = npm_licenses(text, &[]);
    assert_eq!(licensed, Vec::<LicensedPackage>::new());
    assert_eq!(npm_licenses("[]", &[]), Vec::<LicensedPackage>::new());
}

#[test]
fn inventory_licenses_resolve_per_ecosystem_with_version_scope() {
    use crate::license_policy::LicenseInventory;
    let inventory = [
        LicenseInventory {
            package: "react".to_owned(),
            family: "npm".to_owned(),
            license: "MIT".to_owned(),
            versions: "18.2.0".to_owned(),
            text_present: true,
            copyright: Vec::new(),
            texts: Vec::new(),
        },
        LicenseInventory {
            package: "junit:junit".to_owned(),
            family: "maven".to_owned(),
            license: "EPL-1.0".to_owned(),
            versions: "[4.0,5.0)".to_owned(),
            text_present: false,
            copyright: Vec::new(),
            texts: Vec::new(),
        },
        LicenseInventory {
            package: "FSharp.Core".to_owned(),
            family: "nuget".to_owned(),
            license: "MIT".to_owned(),
            versions: "10.1.201".to_owned(),
            text_present: true,
            copyright: Vec::new(),
            texts: Vec::new(),
        },
        LicenseInventory {
            package: "github.com/google/go-cmp".to_owned(),
            family: "go".to_owned(),
            license: "BSD-3-Clause".to_owned(),
            versions: "v0.6.0".to_owned(),
            text_present: false,
            copyright: Vec::new(),
            texts: Vec::new(),
        },
    ];
    let npm_pkgs = [LockedPackage {
        name: "react".to_owned(),
        version: "18.2.0".to_owned(),
        set: "npm".to_owned(),
        is_git: false,
        is_private: false,
        location: None,
        platform: None,
    }];
    let licensed = inventory_licenses(&npm_pkgs, &inventory, "npm");
    assert_eq!(licensed[0].license, "MIT");
    assert!(inventory_text_present(&npm_pkgs[0], &inventory));
    let upgraded = LockedPackage {
        version: "19.0.0".to_owned(),
        ..npm_pkgs[0].clone()
    };
    let licensed_2 = inventory_licenses(slice::from_ref(&upgraded), &inventory, "npm");
    assert_eq!(licensed_2[0].license, "UNKNOWN");
    assert!(!inventory_text_present(&upgraded, &inventory));
    let maven = LockedPackage {
        name: "junit:junit".to_owned(),
        version: "4.13.2".to_owned(),
        set: "maven".to_owned(),
        is_git: false,
        is_private: false,
        location: None,
        platform: None,
    };
    assert_eq!(
        inventory_licenses(slice::from_ref(&maven), &inventory, "maven")[0].license,
        "EPL-1.0"
    );
    let maven_out = LockedPackage {
        version: "5.0.0".to_owned(),
        ..maven
    };
    assert_eq!(
        inventory_licenses(slice::from_ref(&maven_out), &inventory, "maven")[0].license,
        "UNKNOWN"
    );
    let unknown = LockedPackage {
        name: "other".to_owned(),
        version: "1.0.0".to_owned(),
        set: "go".to_owned(),
        is_git: false,
        is_private: false,
        location: None,
        platform: None,
    };
    assert_eq!(
        inventory_licenses(slice::from_ref(&unknown), &inventory, "go")[0].license,
        "UNKNOWN"
    );
    assert!(!inventory_text_present(&unknown, &inventory));
    let neighbour = LockedPackage {
        name: "react-dom".to_owned(),
        ..npm_pkgs[0].clone()
    };
    assert_eq!(
        inventory_licenses(slice::from_ref(&neighbour), &inventory, "npm")[0].license,
        "UNKNOWN"
    );
    assert!(!inventory_text_present(&neighbour, &inventory));
}

#[test]
fn cargo_manifest_license_reads_the_package_table() {
    let manifest = "[package]\nname = \"bytes\"\nlicense = \" MIT \"\n";
    assert_eq!(cargo_manifest_license(manifest).as_deref(), Some("MIT"));
    for text in [
        "not toml [",
        "[dependencies]\n",
        "[package]\nname = \"x\"\n",
        "[package]\nlicense = 1\n",
        "[package]\nlicense = \" \"\n",
    ] {
        assert_eq!(cargo_manifest_license(text), None, "{text}");
    }
}
