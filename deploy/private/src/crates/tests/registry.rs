use super::nested_crate;
use crate::crates::CratesError;
use crate::crates::fetch_published_crate;
use crate::crates::manifest_name;
use crate::crates::registry::index_path;
use crate::stage::PackageFile;
use crate::test_support::{scratch_dir, static_registry};
use dx_ecosystems::Ecosystem;
use std::fs;
use std::path::{Path, PathBuf};

const DEMO_MANIFEST: &str =
    "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n";

fn published_crate(members: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = dx_archive::TarWriter::new();
    for rel_row in members {
        let (rel, body) = *rel_row;
        tar.add_file(&format!("crates_demo-0.0.0/{rel}"), body.as_bytes(), 0o644)
            .expect("append");
    }
    tar.finish().expect("finish tar.gz")
}

fn crates_registry(body: Vec<u8>, index_version: &str, cksum: Option<&str>) -> String {
    let cksum_next = cksum.map_or_else(|| dx_digest::sha256_hex(&body), str::to_owned);
    static_registry(|_| {
        vec![
            (
                format!("/index/{}", index_path("crates_demo")),
                format!(
                    "{{\"name\":\"crates_demo\",\"vers\":\"{index_version}\",\"cksum\":\"{cksum_next}\"}}\n"
                )
                .into_bytes(),
            ),
            ("/dl/crates_demo/0.0.0/download".to_owned(), body),
        ]
    })
}

fn fetch_demo(registry: &str, files: &[PackageFile], dest: &Path) -> Result<PathBuf, CratesError> {
    fetch_published_crate(
        &format!("{registry}/index"),
        &format!("{registry}/dl"),
        "crates_demo",
        "0.0.0",
        files,
        dest,
    )
}

fn pinned_members(manifest: &str) -> Vec<(&str, &str)> {
    vec![
        (
            manifest_name(),
            "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n# normalized\n",
        ),
        ("Cargo.toml.orig", manifest),
        (Ecosystem::Cargo.lockfile(), "version = 4\n"),
        (".cargo_vcs_info.json", "{}\n"),
        ("src/lib.rs", "pub mod parser;\npub mod lexer;\n"),
        ("src/parser/mod.rs", "pub fn parse() -> u8 { 1 }\n"),
    ]
}

#[test]
fn fetch_published_crate_keeps_a_crate_of_pinned_sources() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let body = published_crate(&pinned_members(DEMO_MANIFEST));
    let registry = crates_registry(body.clone(), "0.0.0", None);
    let dest = scratch.path().join("out");
    let path = fetch_demo(&registry, &files, &dest).expect("fetched");
    assert_eq!(path, dest.join("crates_demo-0.0.0.crate"));
    assert_eq!(fs::read(&path).expect("crate"), body);
}

#[test]
fn fetch_published_crate_refuses_a_checksum_mismatch() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let body = published_crate(&pinned_members(DEMO_MANIFEST));
    let registry = crates_registry(body, "0.0.0", Some(&"0".repeat(64)));
    let dest = scratch.path().join("out");
    let error = fetch_demo(&registry, &files, &dest).expect_err("mismatch");
    assert!(
        matches!(error, CratesError::ChecksumMismatch { .. }),
        "{error}"
    );
    assert!(!dest.join("crates_demo-0.0.0.crate").exists());
}

#[test]
fn fetch_published_crate_refuses_a_version_missing_from_the_index() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let body = published_crate(&pinned_members(DEMO_MANIFEST));
    let registry = crates_registry(body, "0.0.1", None);
    let error = fetch_demo(&registry, &files, &scratch.path().join("out")).expect_err("missing");
    assert!(matches!(error, CratesError::NotPublished { .. }), "{error}");
    assert!(error.to_string().contains("crates_demo 0.0.0"), "{error}");
}

#[test]
fn fetch_published_crate_refuses_an_extra_member() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let mut members = pinned_members(DEMO_MANIFEST);
    members.push(("build.rs", "fn main() {}\n"));
    let registry = crates_registry(published_crate(&members), "0.0.0", None);
    let error = fetch_demo(&registry, &files, &scratch.path().join("out")).expect_err("extra");
    let CratesError::ForeignMember {
        ref member, reason, ..
    } = error
    else {
        panic!("{error}");
    };
    assert_eq!(member, "crates_demo-0.0.0/build.rs");
    assert_eq!(reason, "is not a pinned source file");
}

#[test]
fn fetch_published_crate_refuses_a_changed_manifest() {
    let scratch = scratch_dir();
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let changed = format!("{DEMO_MANIFEST}build = \"build.rs\"\n");
    let registry = crates_registry(published_crate(&pinned_members(&changed)), "0.0.0", None);
    let error = fetch_demo(&registry, &files, &scratch.path().join("out")).expect_err("changed");
    let CratesError::ForeignMember {
        ref member,
        reason,
        file_name: _file_name,
    } = error
    else {
        panic!("{error}");
    };
    assert_eq!(member, "crates_demo-0.0.0/Cargo.toml.orig");
    assert_eq!(reason, "differs from the pinned source file");
}
