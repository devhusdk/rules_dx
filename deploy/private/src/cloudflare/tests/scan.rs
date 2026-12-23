use super::{SITE, site};
use crate::cloudflare::error::PagesError;
use crate::cloudflare::scan::{MAX_FILE_BYTES, MAX_FILES, pages_entry_name, pages_scan_site};
use std::fs;
use std::path::Path;

#[test]
fn scan_rejects_executable_payloads() {
    for bad in ["_worker.js", "functions/api.js", "_routes.json"] {
        let dir = site(&[("index.html", "x"), (bad, "x")]);
        let error = pages_scan_site(dir.path()).expect_err(bad);
        assert!(
            matches!(error, PagesError::Executable { .. }),
            "{bad}: {error}"
        );
    }
}

#[test]
fn scan_rejects_an_entry_name_that_is_not_utf8() {
    let raw = dx_test_scratch::non_utf8_name("bad", "");
    assert!(matches!(
        pages_entry_name(Path::new("/site"), raw).expect_err("utf8"),
        PagesError::NotUtf8 {
            dir: _dir,
            name: _name
        }
    ));
}

#[test]
fn scan_rejects_missing_index_empty_and_skipped_names() {
    let dir = site(&[("a.txt", "x")]);
    assert!(matches!(
        pages_scan_site(dir.path()).expect_err("index"),
        PagesError::NoIndex { .. }
    ));
    let empty = dx_test_scratch::tempdir("dx-deploy-");
    assert!(matches!(
        pages_scan_site(empty.path()).expect_err("empty"),
        PagesError::SiteEmpty { .. }
    ));
    let skipped = site(&[("index.html", "x"), ("node_modules/a.js", "x")]);
    assert!(matches!(
        pages_scan_site(skipped.path()).expect_err("skip"),
        PagesError::Skipped { .. }
    ));
    let missing = empty.path().join("absent");
    assert!(matches!(
        pages_scan_site(&missing).expect_err("missing"),
        PagesError::SiteMissing { .. }
    ));
    let file = dir.path().join("a.txt");
    assert!(matches!(
        pages_scan_site(&file).expect_err("file"),
        PagesError::SiteNotDir { root: _root }
    ));
}

#[test]
fn scan_lists_files_sorted_with_sizes() {
    let dir = site(&SITE);
    let files = pages_scan_site(dir.path()).expect("scan");
    let listed: Vec<(&str, u64)> = files
        .iter()
        .map(|item| (item.path.as_str(), item.size))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("app/app_bg.wasm", 4),
            ("assets/data.txt", 4),
            ("index.html", 13)
        ]
    );
}

#[test]
fn scan_rejects_too_many_files() {
    let dir = site(&[("index.html", "x")]);
    for index in 0..MAX_FILES {
        fs::write(dir.path().join(format!("f{index}")), "").expect("file");
    }
    assert!(matches!(
        pages_scan_site(dir.path()).expect_err("count"),
        PagesError::TooManyFiles
    ));
}

#[test]
fn scan_rejects_directory_and_broken_symlinks_and_oversize_files() {
    let dir = site(&[("index.html", "x")]);
    let target = site(&[("real.txt", "x")]);
    dx_os_sys_core::fs::link_dir(target.path(), &dir.path().join("link")).expect("symlink");
    assert!(matches!(
        pages_scan_site(dir.path()).expect_err("symlink"),
        PagesError::SymlinkNotFile { rel } if rel == "link"
    ));
    let broken = site(&[("index.html", "x")]);
    let gone = site(&[]);
    dx_os_sys_core::fs::link_dir(gone.path(), &broken.path().join("gone")).expect("symlink");
    gone.close().expect("remove target");
    assert!(matches!(
        pages_scan_site(broken.path()).expect_err("broken"),
        PagesError::BrokenSymlink { rel, source: _source } if rel == "gone"
    ));
    let big = site(&[("index.html", "x")]);
    let file = fs::File::create(big.path().join("big.bin")).expect("big");
    file.set_len(MAX_FILE_BYTES + 1).expect("len");
    assert!(matches!(
        pages_scan_site(big.path()).expect_err("big"),
        PagesError::TooLarge {
            rel: _rel,
            bytes: _bytes
        }
    ));
}
