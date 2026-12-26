use super::{
    DigestTableError, MIN_CHUNK, Probe, RawDigest, StatCache, Table, diff, digests_at,
    digests_cached_in, probe_all, scan, scan_at, scan_with,
};
use dx_os_sys_core::fs as os_fs;
use dx_test_scratch::{tempdir, write};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn digests_of(root: &Path, rels: &[String]) -> Option<Vec<RawDigest>> {
    digests_cached_in(&dx_path::state::input_stat_cache_path(root), root, rels)
}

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

#[cfg(unix)]
#[test]
fn a_folder_it_cannot_list_is_an_error_that_names_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = tempdir("dx-digest-denied-");
    write(root.path(), "a.txt", "a\n").unwrap();
    write(root.path(), "closed/b.txt", "b\n").unwrap();
    let closed = root.path().join("closed");
    let mode = |bits| fs::set_permissions(&closed, fs::Permissions::from_mode(bits)).unwrap();
    dx_test_scratch::obey_permissions();
    mode(0o000);
    let result = scan_with(root.path(), &mut StatCache::default(), SystemTime::now());
    mode(0o755);
    let error = result.expect_err("closed folder").to_string();
    let start = format!("cannot list {}: ", closed.display());
    assert!(error.starts_with(&start), "{error}");
    assert_eq!(paths(&fresh(root.path())), ["a.txt", "closed/b.txt"]);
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
fn a_chmod_moves_the_ctime_and_rereads_the_content() {
    let root = tempdir("dx-digest-chmod-cache-");
    write(root.path(), "run.sh", "echo\n").unwrap();
    let path = root.path().join("run.sh");
    settle(&path);
    let mut cache = StatCache::default();
    let now = SystemTime::now();
    let _first = scan_with(root.path(), &mut cache, now + hour()).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    let (_table, stats) = scan_with(root.path(), &mut cache, now + hour() * 2).unwrap();
    assert_eq!((stats.hashed, stats.reused), (1, 0));
}

#[test]
fn a_symlink_is_keyed_by_its_target_not_the_target_content() {
    let root = tempdir("dx-digest-link-");
    write(root.path(), "one/a.txt", "1\n").unwrap();
    write(root.path(), "two/a.txt", "2\n").unwrap();
    let link = root.path().join("link");
    let first = root.path().join("one");
    os_fs::link_dir(&first, &link).unwrap();
    let before = fresh(root.path());
    let entry = before.get("link").expect("link entry");
    assert_eq!(entry.link.as_deref(), first.to_str());
    write(root.path(), "one/a.txt", "changed\n").unwrap();
    let edited = fresh(root.path());
    assert_eq!(diff(&before, &edited).modified, ["one/a.txt"]);
    dx_atomic_fs::managed::remove_managed(&link).unwrap();
    os_fs::link_dir(&root.path().join("two"), &link).unwrap();
    let retargeted = diff(&edited, &fresh(root.path()));
    assert_eq!(retargeted.modified, ["link"]);
}

#[test]
fn ignored_trees_count_and_node_modules_does_not() {
    let root = tempdir("dx-digest-ignore-");
    write(
        root.path(),
        "REPO.bazel",
        "ignore_directories([\"*/tests/consumer\"])\n",
    )
    .unwrap();
    write(root.path(), "lua/tests/consumer/hello.lua", "x\n").unwrap();
    write(root.path(), "node_modules/a/index.js", "x\n").unwrap();
    write(root.path(), "web/node_modules/b/index.js", "x\n").unwrap();
    let table = fresh(root.path());
    assert_eq!(
        paths(&table),
        ["REPO.bazel", "lua/tests/consumer/hello.lua"]
    );
}

#[test]
fn untracked_and_gitignored_files_are_counted_without_any_repository() {
    let root = tempdir("dx-digest-untracked-");
    write(root.path(), ".gitignore", "build.log\n").unwrap();
    write(root.path(), "build.log", "x\n").unwrap();
    write(root.path(), "new/file.txt", "x\n").unwrap();
    write(root.path(), ".cache/dx/state", "x\n").unwrap();
    let table = fresh(root.path());
    assert_eq!(paths(&table), [".gitignore", "build.log", "new/file.txt"]);
}

#[test]
fn a_settled_unchanged_file_is_not_read_again() {
    let root = tempdir("dx-digest-hit-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    settle(&root.path().join("a.txt"));
    let mut cache = StatCache::default();
    let now = SystemTime::now();
    let (first, stats) = scan_with(root.path(), &mut cache, now + hour()).unwrap();
    assert_eq!((stats.hashed, stats.reused), (1, 0));
    let (second, again) = scan_with(root.path(), &mut cache, now + hour() * 2).unwrap();
    assert_eq!((again.hashed, again.reused), (0, 1));
    assert_eq!(first, second);
}

fn rewrite_keeping_size_and_mtime(path: &Path, text: &str) {
    let mtime = fs::metadata(path).unwrap().modified().unwrap();
    fs::write(path, text).unwrap();
    set_mtime(path, mtime);
}

#[test]
fn a_rewrite_that_keeps_size_and_mtime_is_read_again_however_late_the_scan() {
    let root = tempdir("dx-digest-ctime-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    let path = root.path().join("a.txt");
    settle(&path);
    let mut cache = StatCache::default();
    let now = SystemTime::now();
    let (first, _stats) = scan_with(root.path(), &mut cache, now + hour()).unwrap();
    rewrite_keeping_size_and_mtime(&path, "bbbb\n");
    let (second, again) = scan_with(root.path(), &mut cache, now + hour() * 2).unwrap();
    assert_eq!((again.hashed, again.reused), (1, 0));
    assert_eq!(diff(&first, &second).modified, ["a.txt"]);
}

#[test]
fn a_tree_scan_sees_a_rewrite_that_keeps_size_and_mtime() {
    let root = tempdir("dx-digest-scan-rewrite-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    let path = root.path().join("a.txt");
    settle(&path);
    let first = scan(root.path()).unwrap();
    rewrite_keeping_size_and_mtime(&path, "bbbb\n");
    assert_eq!(
        diff(&first, &scan(root.path()).unwrap()).modified,
        ["a.txt"]
    );
}

#[test]
fn input_digests_see_a_rewrite_that_keeps_size_and_mtime() {
    let root = tempdir("dx-digest-inputs-rewrite-");
    write(root.path(), "a.bzl", "aaaa\n").unwrap();
    let path = root.path().join("a.bzl");
    settle(&path);
    let rels = vec!["a.bzl".to_owned()];
    let first = digests_of(root.path(), &rels).unwrap();
    rewrite_keeping_size_and_mtime(&path, "bbbb\n");
    assert_ne!(digests_of(root.path(), &rels).unwrap(), first);
}

#[test]
fn an_entry_whose_ctime_is_within_two_seconds_of_the_scan_is_rehashed() {
    let root = tempdir("dx-digest-racy-ctime-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    settle(&root.path().join("a.txt"));
    let mut cache = StatCache::default();
    let now = SystemTime::now();
    let _first = scan_with(root.path(), &mut cache, now).unwrap();
    let (_second, rehash) = scan_with(root.path(), &mut cache, now + hour()).unwrap();
    assert_eq!((rehash.hashed, rehash.reused), (1, 0));
    let (_third, settled) = scan_with(root.path(), &mut cache, now + hour() * 2).unwrap();
    assert_eq!((settled.hashed, settled.reused), (0, 1));
}

#[test]
fn input_digests_keep_entries_of_other_calls_and_drop_deleted_files() {
    let root = tempdir("dx-digest-inputs-merge-");
    write(root.path(), "a.bzl", "aaaa\n").unwrap();
    write(root.path(), "b.bzl", "bbbb\n").unwrap();
    let cache = root.path().join("cache");
    let now = SystemTime::now();
    let only = |rel: &str| vec![rel.to_owned()];
    let a = digests_at(&cache, root.path(), &only("a.bzl"), now + hour()).unwrap();
    let _b = digests_at(&cache, root.path(), &only("b.bzl"), now + hour() * 2).unwrap();
    let kept = StatCache::load(&cache);
    assert_eq!(kept.files.keys().collect::<Vec<_>>(), ["a.bzl", "b.bzl"]);
    assert_eq!(kept.files["a.bzl"].content, a[0]);
    fs::remove_file(root.path().join("a.bzl")).unwrap();
    let _again = digests_at(&cache, root.path(), &only("b.bzl"), now + hour() * 3).unwrap();
    assert_eq!(
        StatCache::load(&cache).files.keys().collect::<Vec<_>>(),
        ["b.bzl"]
    );
}

#[test]
fn input_digests_drop_a_racy_entry_of_another_call() {
    let root = tempdir("dx-digest-inputs-merge-racy-");
    write(root.path(), "a.bzl", "aaaa\n").unwrap();
    write(root.path(), "b.bzl", "bbbb\n").unwrap();
    let cache = root.path().join("cache");
    let now = SystemTime::now();
    let only = |rel: &str| vec![rel.to_owned()];
    let _a = digests_at(&cache, root.path(), &only("a.bzl"), now).unwrap();
    let _b = digests_at(&cache, root.path(), &only("b.bzl"), now + hour()).unwrap();
    assert_eq!(
        StatCache::load(&cache).files.keys().collect::<Vec<_>>(),
        ["b.bzl"]
    );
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
    let now = SystemTime::now();
    let first = scan_at(root.path(), now + hour()).unwrap();
    let mut cache = StatCache::load(&dx_path::state::digest_stat_cache_path(root.path()));
    let (second, stats) = scan_with(root.path(), &mut cache, now + hour() * 2).unwrap();
    assert_eq!((stats.hashed, stats.reused), (0, 1));
    assert_eq!(first, second);
}

#[test]
fn a_table_round_trips_and_rejects_other_versions_or_truncation() {
    let root = tempdir("dx-digest-codec-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    write(root.path(), "dir/ü.txt", "b\n").unwrap();
    os_fs::link_dir(Path::new("dir"), &root.path().join("link")).unwrap();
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
fn input_digests_reuse_a_settled_entry_and_reread_an_edited_file() {
    let root = tempdir("dx-digest-inputs-");
    write(root.path(), "a.bzl", "aaaa\n").unwrap();
    write(root.path(), "b.bzl", "bbbb\n").unwrap();
    let cache = root.path().join("cache");
    let rels = vec!["a.bzl".to_owned(), "b.bzl".to_owned()];
    let now = SystemTime::now();
    let first = digests_at(&cache, root.path(), &rels, now + hour()).unwrap();
    assert_ne!(first[0], first[1]);
    let mut stored = StatCache::load(&cache);
    stored.files.get_mut("a.bzl").unwrap().content = first[1];
    stored.store(&cache).unwrap();
    assert_eq!(
        digests_at(&cache, root.path(), &rels, now + hour() * 2).unwrap(),
        [first[1], first[1]]
    );
    write(root.path(), "a.bzl", "AAAA\n").unwrap();
    let changed = digests_at(&cache, root.path(), &rels, now + hour() * 3).unwrap();
    assert_ne!(changed[0], first[0]);
    assert_ne!(changed[0], first[1]);
    assert_eq!(changed[1], first[1]);
}

#[test]
fn input_digests_are_unavailable_for_a_missing_file() {
    let root = tempdir("dx-digest-inputs-missing-");
    write(root.path(), "a.bzl", "aaaa\n").unwrap();
    let rels = vec!["a.bzl".to_owned(), "gone.bzl".to_owned()];
    assert!(digests_of(root.path(), &rels).is_none());
}

#[test]
fn a_parallel_probe_matches_a_serial_one_with_links_and_vanished_files() {
    let root = tempdir("dx-digest-probe-");
    let mut rels = Vec::new();
    for index in 0..MIN_CHUNK * 3 {
        let name = format!("f{index:04}.txt");
        write(root.path(), &name, "x\n").unwrap();
        rels.push(name.clone());
        if index % 3 == 0 {
            let link = format!("l{index:04}");
            os_fs::link_dir(Path::new(&name), &root.path().join(&link)).unwrap();
            rels.push(link);
        }
        if index % 7 == 0 {
            rels.push(format!("gone{index:04}.txt"));
        }
    }
    let serial = probe_all(root.path(), rels.clone(), 1).unwrap();
    let parallel = probe_all(root.path(), rels.clone(), 8).unwrap();
    assert_eq!(parallel, serial);
    let kept: Vec<&String> = rels.iter().filter(|rel| !rel.starts_with("gone")).collect();
    assert_eq!(
        serial.iter().map(|entry| &entry.0).collect::<Vec<_>>(),
        kept
    );
    assert!(
        serial
            .iter()
            .all(|(rel, probe)| matches!(probe, Probe::Link(_)) == rel.starts_with('l'))
    );
}

#[test]
fn an_unchanged_rescan_keeps_the_stat_cache_and_an_edit_or_a_racy_entry_rehashes() {
    let root = tempdir("dx-digest-store-");
    write(root.path(), "a.txt", "aaaa\n").unwrap();
    write(root.path(), "b.txt", "bbbb\n").unwrap();
    settle(&root.path().join("a.txt"));
    settle(&root.path().join("b.txt"));
    let now = SystemTime::now();
    let first = scan_at(root.path(), now + hour()).unwrap();
    let cache = dx_path::state::digest_stat_cache_path(root.path());
    let stored = SystemTime::now() - hour() * 2;
    set_mtime(&cache, stored);
    assert_eq!(scan_at(root.path(), now + hour() * 2).unwrap(), first);
    assert_eq!(fs::metadata(&cache).unwrap().modified().unwrap(), stored);

    let path = root.path().join("a.txt");
    let racy = now + hour() * 3;
    fs::write(&path, "AAAA\n").unwrap();
    set_mtime(&path, racy);
    let edited = scan_at(root.path(), now + hour() * 3).unwrap();
    assert_eq!(diff(&first, &edited).modified, ["a.txt"]);
    assert_ne!(fs::metadata(&cache).unwrap().modified().unwrap(), stored);

    fs::write(&path, "aaaa\n").unwrap();
    set_mtime(&path, racy);
    let reverted = scan_at(root.path(), now + hour() * 3).unwrap();
    assert_eq!(diff(&edited, &reverted).modified, ["a.txt"]);
    assert_eq!(reverted, first);
}
