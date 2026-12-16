use super::Download;
use super::downloads::{download_store, download_used, scan_downloads};
use super::output_bases_tests::aged;
use core::slice;
use std::fs;
use std::path::{Path, PathBuf};

fn download(root: &Path, key: &str, files: &[(&str, u64)]) -> PathBuf {
    let dir = download_store(root).join("sha256").join(key);
    fs::create_dir_all(&dir).expect("entry");
    for &(name, secs) in files {
        fs::write(dir.join(name), vec![0u8; 10]).expect("file");
        aged(&dir.join(name), secs);
    }
    dir
}

#[test]
fn downloads_are_found_with_their_newest_file_time() {
    let scratch = dx_test_scratch::tempdir("dx-wt-downloads-");
    let root = scratch.path().join("root");
    let old = download(&root, "aaa", &[("file", 100)]);
    let reading = download(&root, "bbb", &[("file", 100), ("id-x", 500)]);
    let writing = download(&root, "ccc", &[("file", 100), ("tmp-1", 900)]);
    fs::create_dir_all(download_store(&root).join("sha256").join("empty")).expect("dir");
    let cache = download_store(&root);
    let found = scan_downloads(
        &[
            cache.clone(),
            cache.clone(),
            download_store(&scratch.path().join("none")),
        ],
        &|| None,
    );
    assert_eq!(
        found,
        vec![
            Download {
                dir: old,
                cache: cache.clone(),
                used: 100,
                bytes: 10,
            },
            Download {
                dir: reading.clone(),
                cache: cache.clone(),
                used: 500,
                bytes: 20,
            },
            Download {
                dir: writing,
                cache,
                used: 900,
                bytes: 20,
            },
        ]
    );
    aged(&reading.join("file"), 700);
    assert_eq!(download_used(&reading), Some(700));
    assert_eq!(download_used(&reading.join("gone")), None);
}

#[test]
fn a_root_without_a_repository_cache_has_no_downloads() {
    let scratch = dx_test_scratch::tempdir("dx-wt-no-downloads-");
    let root = scratch.path().join("root");
    fs::create_dir_all(root.join("cache").join("repos").join("v1").join("contents"))
        .expect("contents");
    assert_eq!(
        scan_downloads(&[download_store(&root)], &|| None),
        Vec::<Download>::new()
    );
}

#[test]
fn scan_downloads_stops_when_the_stop_probe_fires() {
    let scratch = dx_test_scratch::tempdir("dx-wt-stop-downloads-");
    let root = scratch.path().join("root");
    let _unused3 = download(&root, "aaa", &[("file", 100)]);
    let _unused4 = download(&root, "bbb", &[("file", 100)]);
    let cache = download_store(&root);
    assert_eq!(scan_downloads(slice::from_ref(&cache), &|| None).len(), 2);
    assert_eq!(
        scan_downloads(&[cache], &|| Some(15i32)),
        Vec::<Download>::new()
    );
}
