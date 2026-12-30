use crate::license_policy::LicenseInventory;
use crate::locks::{
    LicensedPackage, cargo_cached_license, cargo_env_license, cargo_manifest_license,
    fill_archive_licenses, fill_gem_licenses, gems_with_text, inventory_licenses,
    inventory_text_present,
};
use crate::vuln::LockedPackage;
use core::slice;
use flate2::{Compression, write::GzEncoder};
use std::io::Write as _;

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
fn gem_licenses_come_from_the_cached_gem_the_lock_names() {
    let cache = dx_test_scratch::tempdir("dx-audit-");
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(
        b"--- !ruby/object:Gem::Specification\nname: racc\nversion: !ruby/object:Gem::Version\n  version: 1.8.1\nlicenses:\n- Ruby\n- BSD-2-Clause\n",
    )
    .expect("spec");
    let mut tar = dx_archive::TarWriter::new();
    tar.add_file("metadata.gz", &gzip.finish().expect("gzip"), 0o644)
        .expect("metadata");
    let dir = cache.path().join("content_addressable/sha256/ab12");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("file"), tar.finish_tar().expect("tar")).expect("gem");
    let locks = [(
        "Gemfile.lock".to_owned(),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    racc (1.8.1)\n    rake (13.0.0)\n\nCHECKSUMS\n  racc (1.8.1) sha256=ab12\n  rake (13.0.0) sha256=cd34\n".to_owned(),
    )];
    let unknown = |name: &str, version: &str| LicensedPackage {
        license: "UNKNOWN".to_owned(),
        name: name.to_owned(),
        set: "ruby".to_owned(),
        version: version.to_owned(),
    };
    let mut licensed = [unknown("racc", "1.8.1"), unknown("rake", "13.0.0")];
    let unread = fill_gem_licenses(&mut licensed, &locks, &[cache.path().to_path_buf()], None);
    assert_eq!(licensed[0].license, "Ruby OR BSD-2-Clause");
    assert_eq!(licensed[1].license, "UNKNOWN");
    assert_eq!(unread, ["rake@13.0.0"]);
}

#[test]
fn a_gem_that_is_not_cached_takes_its_license_from_its_gem_server() {
    let locks = [(
        "Gemfile.lock".to_owned(),
        "GEM\n  remote: https://gems.example/\n  specs:\n    rack (2.0.1)\n".to_owned(),
    )];
    let mut licensed = [LicensedPackage {
        license: "UNKNOWN".to_owned(),
        name: "rack".to_owned(),
        set: "ruby".to_owned(),
        version: "2.0.1".to_owned(),
    }];
    let server = |addresses: &[String]| {
        assert_eq!(
            addresses,
            ["https://gems.example/api/v2/rubygems/rack/versions/2.0.1.json"]
        );
        vec![Some(br#"{"name":"rack","licenses":["MIT"]}"#.to_vec())]
    };
    let unread = fill_gem_licenses(&mut licensed, &locks, &[], Some(&server));
    assert_eq!(licensed[0].license, "MIT");
    assert_eq!(unread, Vec::<String>::new());
}

fn cache_archive(cache: &std::path::Path, sha256: &str, body: Vec<u8>) {
    let dir = cache.join("content_addressable/sha256").join(sha256);
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("file"), body).expect("archive");
}

fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = dx_archive::TarWriter::new();
    for (name, body) in files {
        tar.add_file(name, body, 0o644).expect("member");
    }
    tar.finish().expect("tar")
}

#[test]
fn archive_licenses_and_texts_come_from_the_cached_archives_the_hub_lock_names() {
    let cache = dx_test_scratch::tempdir("dx-audit-");
    cache_archive(
        cache.path(),
        "ab01",
        tar_gz(&[("Try-Tiny-0.31/META.json", br#"{"license":["perl_5"]}"#)]),
    );
    cache_archive(
        cache.path(),
        "ab02",
        tar_gz(&[
            (
                "Twice-1.0/META.json",
                br#"{"license":["mit","apache_2_0"]}"#,
            ),
            ("Twice-1.0/LICENSE", b"words"),
        ]),
    );
    cache_archive(
        cache.path(),
        "ab03",
        tar_gz(&[(
            "Vague-1.0/META.json",
            br#"{"license":["mit","restricted"]}"#,
        )]),
    );
    let mut zip = dx_archive::ZipWriter::new();
    zip.add_file("clock-abc/LICENSE", b"words", 0o644)
        .expect("member");
    cache_archive(cache.path(), "ab04", zip.finish().expect("zip"));
    let lock = |name: &str, version: &str, sha256: &str, kind: &str| {
        format!(
            r#"{{"packages":[{{"name":"{name}","version":"{version}","archives":[{{"sha256":"{sha256}","type":"{kind}"}}]}}]}}"#
        )
    };
    let locks = [
        lock("Try-Tiny", "0.31", "ab01", "tar.gz"),
        lock("Twice", "1.0", "ab02", "tar.gz"),
        lock("Vague", "1.0", "ab03", "tar.gz"),
        lock("psr/clock", "v1.0.0", "ab04", "zip"),
    ];
    let package = |license: &str, name: &str, version: &str| LicensedPackage {
        license: license.to_owned(),
        name: name.to_owned(),
        set: "cpan".to_owned(),
        version: version.to_owned(),
    };
    let mut licensed = [
        package("UNKNOWN", "Try-Tiny", "0.31"),
        package("UNKNOWN", "Twice", "1.0"),
        package("UNKNOWN", "Vague", "1.0"),
        package("MIT", "psr/clock", "1.0.0"),
    ];
    let with_text =
        fill_archive_licenses(&mut licensed, &locks, &[cache.path().to_path_buf()]).expect("locks");
    let found: Vec<&str> = licensed.iter().map(|one| one.license.as_str()).collect();
    assert_eq!(
        found,
        [
            "Artistic-1.0-Perl OR GPL-1.0-or-later",
            "MIT OR Apache-2.0",
            "UNKNOWN",
            "MIT"
        ]
    );
    let texts: Vec<&str> = with_text.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(texts, ["Twice", "psr/clock"]);
}

#[test]
fn a_hub_lock_that_does_not_parse_is_an_error() {
    let _error = fill_archive_licenses(&mut [], &["{".to_owned()], &[]).unwrap_err();
}

#[test]
fn gems_have_text_only_when_their_data_holds_a_license_file() {
    let cache = dx_test_scratch::tempdir("dx-audit-");
    for (sha256, member) in [("ab05", "MIT-LICENSE"), ("ab06", "lib/thing.rb")] {
        let mut gem = dx_archive::TarWriter::new();
        gem.add_file("data.tar.gz", &tar_gz(&[(member, b"words")]), 0o644)
            .expect("data");
        cache_archive(cache.path(), sha256, gem.finish_tar().expect("gem"));
    }
    let locks = [(
        "Gemfile.lock".to_owned(),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    with (1.0.0)\n    without (1.0.0)\n\nCHECKSUMS\n  with (1.0.0) sha256=ab05\n  without (1.0.0) sha256=ab06\n".to_owned(),
    )];
    assert_eq!(
        gems_with_text(&locks, &[cache.path().to_path_buf()]),
        [("with".to_owned(), "1.0.0".to_owned())].into()
    );
}

#[test]
fn inventory_licenses_resolve_per_ecosystem_with_version_scope() {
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
    let npm_pkgs = [LockedPackage::new("npm", "react", "18.2.0")];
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
    let maven = LockedPackage::new("maven", "junit:junit", "4.13.2");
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
    let unknown = LockedPackage::new("go", "other", "1.0.0");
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
fn an_inventory_entry_overrides_the_license_a_package_carries() {
    let entry = LicenseInventory {
        package: "own".to_owned(),
        family: "cargo".to_owned(),
        license: "ISC".to_owned(),
        versions: "1.0.0".to_owned(),
        text_present: false,
        copyright: Vec::new(),
        texts: Vec::new(),
    };
    let package = LockedPackage {
        license: Some("MIT".to_owned()),
        ..LockedPackage::new("cargo", "own", "1.0.0")
    };
    let license_with = |inventory: &[LicenseInventory]| {
        inventory_licenses(slice::from_ref(&package), inventory, "cargo")
            .remove(0)
            .license
    };
    assert_eq!(license_with(&[]), "MIT");
    assert_eq!(license_with(&[entry]), "ISC");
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
