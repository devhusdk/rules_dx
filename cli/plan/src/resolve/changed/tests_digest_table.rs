use super::digest_table::{DigestTableError, StatCache, Table, diff, digests_of, scan, scan_with};
use dx_os_sys_core::fs as os_fs;
use dx_test_scratch::{tempdir, write};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn hour() -> Duration {
    Duration::from_secs(3600)
}

fn set_mtime(path: &Path, time: SystemTime) {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(time)
        .expect("set mtime");
}

fn settle(path: &Path) {
    set_mtime(path, SystemTime::now() - hour());
}

fn fresh(root: &Path) -> Table {
    scan_with(root, &mut StatCache::default(), SystemTime::now())
        .expect("scan")
        .0
}

fn paths(table: &Table) -> Vec<&str> {
    table.iter().map(|entry| entry.0).collect()
}

#[test]
fn a_rename_is_one_removal_and_one_addition_with_the_same_digest() {
    let root = tempdir("dx-digest-rename-");
    write(root.path(), "a.txt", "same\n").unwrap();
    let before = fresh(root.path());
    fs::rename(root.path().join("a.txt"), root.path().join("b.txt")).unwrap();
    let after = fresh(root.path());
    let changes = diff(&before, &after);
    assert_eq!(changes.added, ["b.txt"]);
    assert_eq!(changes.removed, ["a.txt"]);
    assert!(changes.modified.is_empty(), "{changes:?}");
    assert_eq!(
        before.get("a.txt").map(|entry| entry.digest),
        after.get("b.txt").map(|entry| entry.digest)
    );
    assert_eq!(changes.paths(), ["a.txt", "b.txt"]);
}

#[test]
fn a_content_edit_is_a_modification() {
    let root = tempdir("dx-digest-edit-");
    write(root.path(), "a.txt", "one\n").unwrap();
    let before = fresh(root.path());
    write(root.path(), "a.txt", "two\n").unwrap();
    let changes = diff(&before, &fresh(root.path()));
    assert_eq!(changes.modified, ["a.txt"]);
    assert!(diff(&before, &before).is_empty());
}

#[test]
fn a_chmod_changes_the_digest_exactly_when_the_exec_bit_flips() {
    let root = tempdir("dx-digest-chmod-");
    write(root.path(), "run.sh", "echo\n").unwrap();
    let before = fresh(root.path());
    assert_eq!(before.get("run.sh").map(|entry| entry.exec), Some(false));
    let path = root.path().join("run.sh");
    os_fs::set_executable(&path).unwrap();
    let exec = os_fs::is_executable(&fs::metadata(&path).unwrap());
    let after = fresh(root.path());
    assert_eq!(after.get("run.sh").map(|entry| entry.exec), Some(exec));
    let changes = diff(&before, &after);
    assert_eq!(changes.modified.len(), usize::from(exec), "{changes:?}");
}

#[test]
fn a_chmod_reuses_the_cached_content_hash() {
    let root = tempdir("dx-digest-chmod-cache-");
    write(root.path(), "run.sh", "echo\n").unwrap();
    let path = root.path().join("run.sh");
    settle(&path);
    let mut cache = StatCache::default();
    let now = SystemTime::now();
    let _first = scan_with(root.path(), &mut cache, now).unwrap();
    os_fs::set_executable(&path).unwrap();
    let (_table, stats) = scan_with(root.path(), &mut cache, now).unwrap();
    assert_eq!((stats.hashed, stats.reused), (0, 1));
}

#[test]
fn a_symlink_is_keyed_by_its_target_not_the_target_content() {
    let root = tempdir("dx-digest-link-");
    write(root.path(), "one.txt", "1\n").unwrap();
    write(root.path(), "two.txt", "2\n").unwrap();
    let link = root.path().join("link");
    os_fs::symlink_file(Path::new("one.txt"), &link).unwrap();
    let before = fresh(root.path());
    let entry = before.get("link").expect("link entry");
    assert_eq!(entry.link.as_deref(), Some("one.txt"));
    write(root.path(), "one.txt", "changed\n").unwrap();
    let edited = fresh(root.path());
    assert_eq!(diff(&before, &edited).modified, ["one.txt"]);
    fs::remove_file(&link).unwrap();
    os_fs::symlink_file(Path::new("two.txt"), &link).unwrap();
    let retargeted = diff(&edited, &fresh(root.path()));
    assert_eq!(retargeted.modified, ["link"]);
}

#[test]
fn bazelignored_trees_count_and_node_modules_does_not() {
    let root = tempdir("dx-digest-ignore-");
    write(root.path(), ".bazelignore", "lua/tests/consumer\n").unwrap();
    write(root.path(), "lua/tests/consumer/hello.lua", "x\n").unwrap();
    write(root.path(), "node_modules/a/index.js", "x\n").unwrap();
    write(root.path(), "web/node_modules/b/index.js", "x\n").unwrap();
    let table = fresh(root.path());
    assert_eq!(
        paths(&table),
        [".bazelignore", "lua/tests/consumer/hello.lua"]
    );
}

#[test]
fn untracked_and_gitignored_files_are_counted_without_any_repository() {
    let root = tempdir("dx-digest-untracked-");
    write(root.path(), ".gitignore", "build.log\n").unwrap();
    write(root.path(), "build.log", "x\n").unwrap();
    write(root.path(), "new/file.txt", "x\n").unwrap();
    write(root.path(), ".dx/local/state", "x\n").unwrap();
    let table = fresh(root.path());
    assert_eq!(paths(&table), [".gitignore", "build.log", "new/file.txt"]);
}

#[test]
fn a_stat_cache_hit_never_reads_the_content() {
    let root = tempdir("dx-digest-hit-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    let path = root.path().join("a.txt");
    settle(&path);
    let mut cache = StatCache::default();
    let now = SystemTime::now();
    let (first, stats) = scan_with(root.path(), &mut cache, now).unwrap();
    assert_eq!((stats.hashed, stats.reused), (1, 0));
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "bbbb\n").unwrap();
    set_mtime(&path, mtime);
    let (second, again) = scan_with(root.path(), &mut cache, now).unwrap();
    assert_eq!((again.hashed, again.reused), (0, 1));
    assert_eq!(first, second);
}

#[test]
fn an_entry_modified_within_two_seconds_of_the_scan_is_rehashed() {
    let root = tempdir("dx-digest-racy-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    let path = root.path().join("a.txt");
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let mut cache = StatCache::default();
    let (first, _stats) =
        scan_with(root.path(), &mut cache, mtime + Duration::from_secs(1)).unwrap();
    fs::write(&path, "bbbb\n").unwrap();
    set_mtime(&path, mtime);
    let (second, rehash) = scan_with(root.path(), &mut cache, mtime + hour()).unwrap();
    assert_eq!((rehash.hashed, rehash.reused), (1, 0));
    assert_eq!(diff(&first, &second).modified, ["a.txt"]);
    let (_third, settled) = scan_with(root.path(), &mut cache, mtime + hour() * 2).unwrap();
    assert_eq!((settled.hashed, settled.reused), (0, 1));
}

#[test]
fn the_persisted_stat_cache_serves_the_next_scan() {
    let root = tempdir("dx-digest-persist-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    settle(&root.path().join("a.txt"));
    let first = scan(root.path()).unwrap();
    let mut cache = StatCache::load(&dx_path::state::digest_stat_cache_path(root.path()));
    let (second, stats) = scan_with(root.path(), &mut cache, SystemTime::now()).unwrap();
    assert_eq!((stats.hashed, stats.reused), (0, 1));
    assert_eq!(first, second);
}

#[test]
fn a_table_round_trips_and_rejects_other_versions_or_truncation() {
    let root = tempdir("dx-digest-codec-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    write(root.path(), "dir/ü.txt", "b\n").unwrap();
    os_fs::symlink_file(Path::new("a.txt"), &root.path().join("link")).unwrap();
    let table = fresh(root.path());
    let bytes = table.encode();
    assert_eq!(Table::decode(&bytes).unwrap(), table);
    let mut other = bytes.clone();
    other[4] = 2;
    assert!(matches!(
        Table::decode(&other),
        Err(DigestTableError::Malformed)
    ));
    assert!(matches!(
        Table::decode(&bytes[..bytes.len() - 1]),
        Err(DigestTableError::Malformed)
    ));
    assert!(matches!(
        Table::decode(b"junk"),
        Err(DigestTableError::Malformed)
    ));
}

#[test]
fn input_digests_follow_content_and_skip_unchanged_reads() {
    let root = tempdir("dx-digest-inputs-");
    write(root.path(), "a.bzl", "aaaa\n").unwrap();
    write(root.path(), "b.bzl", "bbbb\n").unwrap();
    settle(&root.path().join("a.bzl"));
    settle(&root.path().join("b.bzl"));
    let rels = vec!["a.bzl".to_owned(), "b.bzl".to_owned()];
    let first = digests_of(root.path(), &rels).unwrap();
    assert_ne!(first[0], first[1]);
    assert_eq!(digests_of(root.path(), &rels).unwrap(), first);
    assert!(dx_path::state::input_stat_cache_path(root.path()).is_file());
    write(root.path(), "a.bzl", "AAAA\n").unwrap();
    let changed = digests_of(root.path(), &rels).unwrap();
    assert_ne!(changed[0], first[0]);
    assert_eq!(changed[1], first[1]);
}

#[test]
fn input_digests_are_unavailable_for_a_missing_file() {
    let root = tempdir("dx-digest-inputs-missing-");
    write(root.path(), "a.bzl", "aaaa\n").unwrap();
    let rels = vec!["a.bzl".to_owned(), "gone.bzl".to_owned()];
    assert!(digests_of(root.path(), &rels).is_none());
}
