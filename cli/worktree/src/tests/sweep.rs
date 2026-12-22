use crate::bazelisk::Bazelisk;
use crate::host::Host as _;
use crate::host::Server;
use crate::ops;
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_error::notice::NoticeCode;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

const MESSAGE_BASES: &str = "removed 1 Bazel install base(s) unused for 7 days";

pub(super) fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_secs(secs))
        .expect("in range")
}

fn roots_of(fixture: &Fixture, host: &FakeHost) -> PathBuf {
    let roots = fixture.main.with_file_name("sweep-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    roots
}

fn labelled_base(roots: &Path, name: &str, label: &str, used: u64) -> PathBuf {
    labelled_at(install_dir(roots, name), label, used)
}

fn labelled_at(install: PathBuf, label: &str, used: u64) -> PathBuf {
    dx_test_scratch::write(&install, "build-label.txt", label).unwrap();
    install_at(install, at(used))
}

#[test]
fn the_sweep_drops_only_old_install_bases_no_server_or_pin_uses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let now = host.now();
    let old = labelled_base(&roots, "old", "9.0.0", now - 8 * DAY);
    let fresh = labelled_base(&roots, "fresh", "8.0.0", now - 2 * DAY);
    let used = labelled_base(&roots, "used", "9.0.0", now - 8 * DAY);
    let pinned = labelled_base(&roots, "pinned", "9.1.0", now - 8 * DAY);
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 0,
        workspace: None,
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: Some(used.clone()),
    });
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(warning.code, NoticeCode::BazelUnused);
    assert_eq!(warning.message, MESSAGE_BASES);
    assert!(!old.exists());
    assert!(fresh.exists(), "an install base used 2 days ago stays");
    assert!(used.exists(), "a live server's install base stays");
    assert!(pinned.exists(), "a pinned version's install base stays");
}

#[test]
fn the_sweep_keeps_the_newest_install_base_of_a_version_and_drops_the_others_after_a_day() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let now = host.now();
    let mut kept = Vec::new();
    let mut replaced = Vec::new();
    for label in ["9.1.0", "9.0.0"] {
        kept.push(labelled_base(
            &roots,
            &format!("{label}-newest"),
            label,
            now - 60,
        ));
        kept.push(labelled_base(
            &roots,
            &format!("{label}-today"),
            label,
            now - DAY + 1,
        ));
        replaced.push(labelled_base(
            &roots,
            &format!("{label}-older"),
            label,
            now - DAY,
        ));
    }
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(
        warning.message,
        "removed 2 Bazel install base(s) replaced by a newer one of the same version"
    );
    for base in &kept {
        assert!(base.exists(), "{}", base.display());
    }
    for base in &replaced {
        assert!(!base.exists(), "{}", base.display());
    }
}

#[test]
fn what_is_left_of_a_deleted_install_base_replaces_nothing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let now = host.now();
    let kept = labelled_base(&roots, "kept", "9.1.0", now - 2 * DAY);
    let newer = install_dir(&roots, "newer");
    let left = ["1-1.deleted", "1-1.moved"]
        .map(|end| labelled_at(newer.with_extension(end), "9.1.0", now - 60));
    let of_bazel = labelled_at(newer.with_file_name("a-b-c.deleted"), "9.1.0", now - 60);
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(
        warning.message,
        "removed what was left of 2 Bazel install base(s)"
    );
    assert!(kept.exists() && of_bazel.exists());
    assert!(left.iter().all(|dir| !dir.exists()));
}

#[test]
fn a_newer_install_base_in_another_root_replaces_nothing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let other = roots.with_file_name("other-roots");
    host.roots.lock().expect("roots").push(other.clone());
    let now = host.now();
    let newest = labelled_base(&roots, "newest", "9.1.0", now - 60);
    let kept = labelled_base(&other, "kept", "9.1.0", now - 2 * DAY);
    let replaced = labelled_base(&other, "replaced", "9.1.0", now - 3 * DAY);
    let _swept = ops::sweep(&pool, &host).expect("a sweep message");
    assert!(newest.exists());
    assert!(kept.exists(), "Bazel uses only installs of its own root");
    assert!(!replaced.exists());
}

#[cfg(unix)]
#[test]
fn the_sweep_counts_a_build_as_use_of_its_install_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let extracted = host.now() - 8 * DAY;
    let build_with = |name: &str, label: &str| {
        let install = labelled_base(&roots, name, label, extracted);
        let base = output_base(&roots, &format!("{name}-output"), &fixture.main);
        symlink(&install, base.join("install")).expect("install link");
        host.build_in(&base);
        install
    };
    let idle = build_with("idle", "no_version");
    host.advance(1);
    let first = build_with("first", "no_version");
    host.advance(DAY - 1);
    let second = build_with("second", "no_version");
    let unpinned = build_with("unpinned", "9.0.0");
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(
        warning.message,
        "removed 1 Bazel install base(s) replaced by a newer one of the same version"
    );
    assert!(!idle.exists(), "no build used it for a day");
    for base in [&first, &second, &unpinned] {
        assert!(base.exists(), "{}", base.display());
    }
}

#[test]
fn the_sweep_drops_bazel_versions_unused_for_a_week() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let now = host.now();
    let pinned = bazel_binary(&home, "bazelbuild", "9.1.0", "aa");
    let old = bazel_binary(&home, "bazelbuild", "9.0.0", "bb");
    let ran = bazel_binary(&home, "bazelbuild", "8.0.0", "cc");
    let _ran_base = labelled_base(&roots, "ran", "8.0.0", now - DAY);
    let fetched = bazel_binary(&home, "bazelbuild", "7.0.0", "dd");
    set_time(
        &home.join("downloads/metadata/bazelbuild/bazel-7.0.0-linux-x86_64"),
        now - 3 * DAY,
    );
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(
        warning.message,
        "removed 1 Bazel version(s) unused for 7 days"
    );
    assert!(!old.exists());
    assert!(pinned.exists(), "a pinned version stays");
    assert!(
        ran.exists(),
        "a version whose install base Bazel touched a day ago stays"
    );
    assert!(fetched.exists(), "a version fetched 3 days ago stays");
}

#[test]
fn a_bazel_version_dx_cannot_resolve_stops_only_the_cleanup_of_unused_versions() {
    for (checkout, variable) in [("last_green\n", None), ("9.1.0\n", Some("last_green"))] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, home) = bazelisk_host(&fixture, checkout);
        *host.bazelisk.lock().expect("bazelisk") =
            Some(Bazelisk::new(home.clone(), variable.map(str::to_owned)));
        let roots = roots_of(&fixture, &host);
        let now = host.now();
        let _newest = labelled_base(&roots, "newest", "9.1.0", now);
        let replaced = labelled_base(&roots, "replaced", "9.1.0", now - DAY);
        let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
        let unused = [
            labelled_base(&roots, "unused", "9.0.0", now - 8 * DAY),
            bazel_binary(&home, "bazelbuild", "9.0.0", "aa"),
        ];
        let warning = ops::sweep(&pool, &host).expect("a sweep message");
        let named_by = variable.map_or_else(
            || pool.main.display().to_string(),
            |_| "USE_BAZEL_VERSION".to_owned(),
        );
        assert_eq!(
            warning.message,
            format!(
                "removed 1 Bazel install base(s) replaced by a newer one of the same version; \
                 removed 1 orphaned output base(s); \
                 kept the unused Bazel versions, because dx cannot resolve the one named by {named_by}"
            )
        );
        assert!(!replaced.exists() && emptied(&orphan), "{named_by}");
        for dir in &unused {
            assert!(dir.exists(), "{named_by}: {}", dir.display());
        }
    }
}

#[test]
fn the_sweep_runs_at_most_once_a_day() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let now = host.now();
    let first = labelled_base(&roots, "first", "9.0.0", now - 8 * DAY);
    assert!(ops::sweep(&pool, &host).is_some());
    assert!(!first.exists());
    let second = labelled_base(&roots, "second", "9.0.0", now - 8 * DAY);
    assert_eq!(ops::sweep(&pool, &host), None);
    assert!(
        second.exists(),
        "a sweep within a day of the last one waits"
    );
    host.advance(DAY);
    assert!(ops::sweep(&pool, &host).is_some());
    assert!(!second.exists());
}

#[test]
fn a_stamp_from_the_future_does_not_stop_the_sweep() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let now = host.now();
    fs::create_dir_all(&fixture.cache).expect("cache");
    fs::write(
        fixture.cache.join("bazel-sweep"),
        (now + 30 * DAY).to_string(),
    )
    .expect("stamp");
    let old = labelled_base(&roots, "old", "9.0.0", now - 8 * DAY);
    assert!(ops::sweep(&pool, &host).is_some());
    assert!(!old.exists());
}

#[test]
fn the_sweep_keeps_everything_while_it_cannot_list_servers() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let old = labelled_base(&roots, "old", "9.0.0", host.now() - 8 * DAY);
    host.ps_missing.store(true, Ordering::SeqCst);
    assert_eq!(ops::sweep(&pool, &host), None);
    assert!(old.exists());
}

#[test]
fn add_and_release_sweep_while_the_disk_has_room() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    host.live(10);
    host.script_space(&[OK]);
    let roots = roots_of(&fixture, &host);
    let newest = labelled_base(&roots, "newest", "9.1.0", host.now() - DAY);
    let old = labelled_base(&roots, "old", "9.0.0", host.now() - 8 * DAY);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    assert!(
        added
            .warnings
            .iter()
            .any(|warning| warning.message == MESSAGE_BASES),
        "{:?}",
        added.warnings
    );
    assert!(!old.exists());
    host.advance(DAY);
    let later = labelled_base(&roots, "later", "9.0.0", host.now() - 8 * DAY);
    let released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    assert!(
        released
            .warnings
            .iter()
            .any(|warning| warning.message == MESSAGE_BASES),
        "{:?}",
        released.warnings
    );
    assert!(!later.exists());
    assert!(
        newest.exists(),
        "a slot without a .bazelversion keeps the newest release"
    );
}

#[test]
fn the_sweep_drops_output_bases_of_deleted_workspaces_no_server_uses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
    let served = orphan_base(&host, &roots, "served", &fixture.cache.join("also-gone"));
    let live = output_base(&roots, "live", &fixture.main);
    let entered = orphan_base(&host, &roots, "entered", &fixture.cache.join("gone-too"));
    host.occupied
        .lock()
        .expect("occupied")
        .push(entered.join("external"));
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 0,
        workspace: None,
        output_base: Some(served.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(warning.code, NoticeCode::BazelUnused);
    assert_eq!(warning.message, "removed 1 orphaned output base(s)");
    assert!(emptied(&orphan));
    assert!(!emptied(&served), "a live server's output base stays");
    assert!(
        !emptied(&live),
        "the output base of an existing workspace stays"
    );
    assert!(
        !emptied(&entered),
        "an output base a process runs inside stays"
    );
}

#[test]
fn prune_and_the_sweep_drop_old_downloads_of_a_repository_cache_a_workspace_rc_names() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let roots = roots_of(&fixture, &host);
    let workspace = fixture.cache.join("upstream");
    let cache = fixture.cache.join("upstream-repo-cache");
    dx_test_scratch::write(
        &workspace,
        ".bazelrc",
        &format!("common --repository_cache={}\n", cache.display()),
    )
    .unwrap();
    let _base = output_base(&roots, "upstream", &workspace);
    let store = cache.join("content_addressable");
    let entry = |key: &str, used: u64| {
        let dir = store.join("sha256").join(key);
        dx_test_scratch::write(&dir, "file", "tarball").unwrap();
        set_time(&dir.join("file"), used);
        dir
    };
    let old = entry("old", STALE);
    let recent = entry("recent", host.now() - 29 * DAY);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    assert_eq!(plan.downloads[0].cache, store);
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(
        warning.message,
        "removed 1 repository cache download(s) unused for 30 days"
    );
    assert!(!old.exists());
    assert!(recent.exists(), "a download used within 30 days stays");
}
