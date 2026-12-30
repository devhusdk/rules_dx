use super::*;
use dx_lockfiles::npm_registries::npmrc;
use std::cell::RefCell;

const DIGEST: &str = "sha512-q80=";

const LOCK: &str = "lockfileVersion: '9.0'\npackages:\n  cached@1.0.0:\n    resolution: {integrity: sha512-q80=}\n  '@own/remote@2.0.0':\n    resolution: {integrity: sha512-7w==}\n  gone@3.0.0:\n    resolution: {integrity: sha512-7w==}\n  elsewhere@4.0.0:\n    resolution: {tarball: https://example.com/e.tgz}\n";

fn unknown(name: &str, version: &str) -> LicensedPackage {
    LicensedPackage {
        license: "UNKNOWN".to_owned(),
        name: name.to_owned(),
        set: "npm".to_owned(),
        version: version.to_owned(),
    }
}

fn cache_of(manifest: &[u8]) -> tempfile::TempDir {
    let cache = dx_test_scratch::tempdir("dx-audit-");
    let mut tar = dx_archive::TarWriter::new();
    tar.add_file("node/package.json", manifest, 0o644)
        .expect("manifest");
    tar.add_file("node/License.md", b"words", 0o644)
        .expect("license");
    let dir = cache.path().join("content_addressable/sha512/abcd");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("file"), tar.finish().expect("tar")).expect("archive");
    assert_eq!(
        cache_key(DIGEST),
        Some(("sha512", "abcd".to_owned())),
        "the folder is the digest in hex"
    );
    cache
}

#[test]
fn cached_tarballs_answer_first_and_the_registry_answers_for_the_rest() {
    let cache = cache_of(br#"{"license":"MIT"}"#);
    let locks = [NpmLock {
        format: NpmFormat::Pnpm,
        registries: npmrc("@own:registry=https://own.example.com/npm/\n"),
        text: LOCK.to_owned(),
    }];
    let asked = RefCell::new(Vec::new());
    let registry = |urls: &[String]| {
        asked.borrow_mut().push(urls.to_vec());
        urls.iter()
            .map(|url| (!url.contains("gone")).then(|| br#"{"license":"ISC"}"#.to_vec()))
            .collect()
    };
    let mut licensed = [
        unknown("cached", "1.0.0"),
        unknown("@own/remote", "2.0.0"),
        unknown("gone", "3.0.0"),
        unknown("elsewhere", "4.0.0"),
    ];
    let unread = fill_npm_licenses(
        &mut licensed,
        &locks,
        &[cache.path().to_path_buf()],
        Some(&registry),
    );
    let found: Vec<&str> = licensed
        .iter()
        .map(|entry| entry.license.as_str())
        .collect();
    assert_eq!(found, ["MIT", "ISC", "UNKNOWN", "UNKNOWN"]);
    assert_eq!(unread, ["gone@3.0.0"]);
    assert_eq!(
        *asked.borrow(),
        [[
            "https://own.example.com/npm/@own/remote/2.0.0",
            "https://registry.npmjs.org/gone/3.0.0"
        ]],
        "the registry is asked once, for all of them"
    );
    assert_eq!(
        npm_packages_with_text(&locks, &[cache.path().to_path_buf()]),
        BTreeSet::from([("cached".to_owned(), "1.0.0".to_owned())])
    );
    let mut offline = [unknown("@own/remote", "2.0.0")];
    assert_eq!(
        fill_npm_licenses(&mut offline, &locks, &[], None),
        ["@own/remote@2.0.0"]
    );
    assert_eq!(offline[0].license, "UNKNOWN");
}

#[test]
fn a_deno_lock_answers_for_its_packages_from_the_cache_and_the_registry() {
    let cache = cache_of(br#"{"license":"MIT"}"#);
    let locks = [NpmLock {
        format: NpmFormat::Deno,
        registries: Vec::new(),
        text: r#"{"version":"5","npm":{
            "cached@1.0.0":{"integrity":"sha512-q80="},
            "remote@2.0.0":{"integrity":"sha512-7w=="},
            "elsewhere@4.0.0":{"tarball":"https://example.com/e.tgz"}}}"#
            .to_owned(),
    }];
    let registry = |urls: &[String]| {
        urls.iter()
            .map(|_| Some(br#"{"license":"ISC"}"#.to_vec()))
            .collect()
    };
    let mut licensed = [
        unknown("cached", "1.0.0"),
        unknown("remote", "2.0.0"),
        unknown("elsewhere", "4.0.0"),
    ];
    let unread = fill_npm_licenses(
        &mut licensed,
        &locks,
        &[cache.path().to_path_buf()],
        Some(&registry),
    );
    let found: Vec<&str> = licensed
        .iter()
        .map(|entry| entry.license.as_str())
        .collect();
    assert_eq!(found, ["MIT", "ISC", "UNKNOWN"]);
    assert_eq!(unread, Vec::<String>::new());
}

#[test]
fn a_manifest_declares_a_license_in_any_of_its_forms() {
    for (manifest, expected) in [
        (r#"{"license":"MIT"}"#, Some("MIT")),
        (r#"{"license":{"type":"ISC"}}"#, Some("ISC")),
        (
            r#"{"licenses":[{"type":"MIT"},{"type":"Apache-2.0"}]}"#,
            Some("MIT OR Apache-2.0"),
        ),
        (r#"{"license":"SEE LICENSE IN LICENSE.md"}"#, None),
        (r#"{"license":""}"#, None),
        (r#"{"licenses":[]}"#, None),
        (r#"{"licenses":[{"url":"x"}]}"#, None),
        (r#"{"name":"bare"}"#, None),
        ("not json", None),
    ] {
        assert_eq!(
            declared_license(manifest.as_bytes()).as_deref(),
            expected,
            "{manifest}"
        );
    }
}
