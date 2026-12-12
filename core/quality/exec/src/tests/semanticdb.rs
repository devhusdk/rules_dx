use super::temp;
use crate::semanticdb::{Limits, extract};
use std::fs;
use std::path::Path;

fn jar(root: &Path, entries: &[(&str, &[u8])]) -> std::path::PathBuf {
    let mut zip = dx_archive_testing::RawZip::new();
    for (name, data) in entries {
        zip.add_file(name, data).expect("entry");
    }
    let path = root.join("owned.jar");
    fs::write(&path, zip.finish().expect("finish")).expect("jar");
    path
}

#[test]
fn only_semanticdb_members_are_extracted() {
    let root = temp("semanticdb-ok");
    let jar = jar(
        &root,
        &[
            ("META-INF/semanticdb/a/A.semanticdb", b"db"),
            ("A.class", b"class"),
        ],
    );
    let into = root.join("out");
    extract(&jar, &into, Limits::DEFAULT).expect("extract");
    assert_eq!(
        fs::read(into.join("META-INF/semanticdb/a/A.semanticdb")).expect("db"),
        b"db"
    );
    assert!(!into.join("A.class").exists());
}

#[test]
fn unsafe_member_names_are_refused() {
    for name in [
        "META-INF/semanticdb/../../escape",
        "META-INF/semanticdb//x",
        "META-INF/semanticdb/a\\b",
        "META-INF/semanticdb/c:x",
        "META-INF/semanticdb/NUL",
    ] {
        let root = temp("semanticdb-unsafe");
        let jar = jar(&root, &[(name, b"x")]);
        let err = extract(&jar, &root.join("out"), Limits::DEFAULT).expect_err(name);
        assert!(err.contains("archive member name"), "{name}: {err}");
        assert!(!root.join("escape").exists(), "{name}");
    }
}

#[test]
fn members_outside_the_prefix_are_not_validated() {
    let root = temp("semanticdb-skipped");
    let jar = jar(&root, &[("../escape", b"x")]);
    extract(&jar, &root.join("out"), Limits::DEFAULT).expect("skipped");
    assert!(!root.join("escape").exists());
}

#[test]
fn oversize_members_are_refused() {
    let big = [0u8; 64];
    let entry = ("META-INF/semanticdb/a", &big[..]);
    let other = ("META-INF/semanticdb/b", &big[..]);
    let cases = [
        (
            "entry",
            Limits {
                entry_bytes: 10,
                ..Limits::DEFAULT
            },
            "size cap",
        ),
        (
            "total",
            Limits {
                total_bytes: 100,
                ..Limits::DEFAULT
            },
            "size cap",
        ),
        (
            "count",
            Limits {
                entries: 1,
                ..Limits::DEFAULT
            },
            "more than 1 entries",
        ),
    ];
    for (label, limits, want) in cases {
        let root = temp("semanticdb-limits");
        let jar = jar(&root, &[entry, other]);
        let err = extract(&jar, &root.join("out"), limits).expect_err(label);
        assert!(err.contains(want), "{label}: {err}");
    }
}
