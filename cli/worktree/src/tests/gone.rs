use crate::host::Host as _;
use crate::ops;
use crate::pool::Pool;
use core::time::Duration;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::*;

const WEEK: u64 = 7 * DAY;

type Cleanup = fn(&Pool, &FakeHost);

const CLEANUPS: [(&str, u64, Cleanup); 3] = [
    ("prune", DAY, prune),
    ("low disk", DAY, low_disk),
    ("sweep", WEEK, sweep),
];

fn prune(pool: &Pool, host: &FakeHost) {
    drop(ops::prune(pool, host, true, false, None).expect("prune"));
}

fn low_disk(pool: &Pool, host: &FakeHost) {
    host.script_space(&[LOW]);
    drop(ops::reclaim_if_low(pool, host, None).expect("reclaim"));
}

fn sweep(pool: &Pool, host: &FakeHost) {
    drop(ops::sweep(pool, host));
}

fn host_with_root(fixture: &Fixture) -> (FakeHost, PathBuf) {
    let (host, _home) = bazelisk_host(fixture, "9.1.0\n");
    let root = fixture.cache.with_file_name("projects");
    host.roots.lock().expect("roots").push(root.clone());
    (host, root)
}

#[test]
fn an_orphaned_output_base_goes_only_after_its_minimum_age() {
    for (name, age, cleanup) in CLEANUPS {
        for (unused, stays) in [(age - 1, true), (age, false)] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let (host, root) = host_with_root(&fixture);
            let base = output_base(&root, "orphan", &fixture.cache.join("gone"));
            host.build_in(&base);
            host.advance(unused);
            cleanup(&pool, &host);
            assert_eq!(!emptied(&base), stays, "{name} after {unused} s");
        }
    }
}

#[test]
fn an_orphaned_output_base_whose_last_use_is_unknown_stays() {
    for (name, _age, cleanup) in CLEANUPS {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, root) = host_with_root(&fixture);
        let base = output_base(&root, "orphan", &fixture.cache.join("gone"));
        cleanup(&pool, &host);
        assert!(!emptied(&base), "{name}");
    }
}

#[test]
fn directories_that_only_look_like_install_bases_stay() {
    for (name, _age, cleanup) in CLEANUPS {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, root) = host_with_root(&fixture);
        let old = UNIX_EPOCH
            .checked_add(Duration::from_secs(host.now() - 8 * DAY))
            .expect("in range");
        let bazel = install_base_at(&root, "0123abcd", old);
        let installed = ["bin", "lib"].map(|dir| {
            dx_test_scratch::write(&root, &format!("install/{dir}/tool"), "mine").unwrap();
            let dir = root.join("install").join(dir);
            dx_test_scratch::set_modified(&dir, old).expect("age");
            dir
        });
        cleanup(&pool, &host);
        assert!(!bazel.exists(), "{name}");
        for dir in installed {
            assert!(dir.join("tool").exists(), "{name}: {}", dir.display());
        }
    }
}

#[test]
fn prune_keeps_the_source_build_of_a_linked_worktree() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    let build = source_build(&fixture, "linked", &hand);
    prune(&pool, &host);
    assert!(!emptied(&build));
    fs::remove_dir_all(&hand).expect("remove checkout");
    prune(&pool, &host);
    assert!(emptied(&build));
}

type UseAgain = fn(&Path, &Path) -> Option<File>;

#[test]
fn prune_keeps_a_source_build_that_is_used_again_after_the_plan() {
    let ways: [(&str, UseAgain); 2] = [
        ("a build started", |build, _checkout| {
            let lock = File::create(build.join("lock")).expect("lock");
            lock.lock().expect("hold lock");
            Some(lock)
        }),
        ("its checkout is back", |_build, checkout| {
            fs::create_dir_all(checkout.join(".git")).expect("checkout");
            None
        }),
    ];
    for (name, use_again) in ways {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let checkout = fixture.cache.with_file_name("away");
        let build = source_build(&fixture, "build", &checkout);
        let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
        let _held = use_again(&build, &checkout);
        let applied =
            ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
        let skipped: Vec<(PathBuf, &str)> = applied
            .skipped_bases
            .into_iter()
            .map(|base| (base.dir, base.reason))
            .collect();
        assert_eq!(skipped, [(build.clone(), "busy")], "{name}");
        assert!(
            build.join("src").exists() && build.join("checkout").exists(),
            "{name}"
        );
    }
}

#[test]
fn prune_drops_a_source_build_only_after_its_minimum_age() {
    for (unused, stays) in [(DAY - 1, true), (DAY, false)] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, root) = host_with_root(&fixture);
        let build = source_build(&fixture, "gone", &fixture.cache.join("gone"));
        let base = output_base(&root, "source", &build.join("src"));
        host.build_in(&base);
        host.advance(unused);
        prune(&pool, &host);
        assert_eq!(
            (!emptied(&build), !emptied(&base)),
            (stays, stays),
            "{unused}"
        );
    }
}

#[test]
fn only_a_source_build_with_an_unreadable_checkout_file_is_kept_and_named() {
    for (name, content, stays) in [
        ("missing", None, false),
        ("not UTF-8", Some(b"/work/\xff"), true),
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let build = source_build(&fixture, "build", &fixture.cache.join("gone"));
        let file = build.join("checkout");
        match content {
            Some(bytes) => fs::write(&file, bytes).expect("checkout"),
            None => fs::remove_file(&file).expect("checkout"),
        }
        let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
        assert_eq!(!emptied(&build), stays, "{name}");
        let kept: Vec<(PathBuf, &str)> = pruned
            .plan
            .kept_bases
            .into_iter()
            .map(|base| (base.workspace, base.reason))
            .collect();
        let named: Vec<(PathBuf, &str)> =
            stays.then_some((file, "unreadable")).into_iter().collect();
        assert_eq!(kept, named, "{name}");
    }
}

fn source_build(fixture: &Fixture, key: &str, checkout: &Path) -> PathBuf {
    let dir = fixture.cache.with_file_name("source").join(key);
    fs::create_dir_all(dir.join("src")).expect("src");
    fs::write(dir.join("checkout"), checkout.to_string_lossy().as_bytes()).expect("checkout");
    dir
}

#[test]
fn a_worktree_on_a_missing_disk_keeps_its_staged_changes() {
    let ways: [(&str, Cleanup); 4] = [
        ("add after a slot is deleted by hand", |pool, host| {
            let me = who("s1", 10);
            let slot = ops::add(pool, host, &me, &create("feature/a")).expect("a");
            fs::remove_dir_all(&slot.path).expect("delete slot");
            let _added = ops::add(pool, host, &me, &create("feature/b")).expect("b");
        }),
        ("release of a slot deleted by hand", |pool, host| {
            let me = who("s1", 10);
            let slot = ops::add(pool, host, &me, &create("feature/a")).expect("a");
            fs::remove_dir_all(&slot.path).expect("delete slot");
            let _released = ops::release(pool, host, &me, &slot.path, false).expect("release");
        }),
        ("prune of an idle slot", |pool, host| {
            let me = who("s1", 10);
            let slot = ops::add(pool, host, &me, &create("feature/a")).expect("a");
            let _released = ops::release(pool, host, &me, &slot.path, true).expect("release");
            host.advance(31 * DAY);
            prune(pool, host);
            assert!(!slot.path.exists());
        }),
        ("a failed add", |pool, host| {
            let me = who("s1", 10);
            let heads = pool.main.join(".git/refs/heads/feature");
            fs::create_dir_all(&heads).expect("heads");
            fs::write(heads.join("x.lock"), "").expect("lock");
            let _error = ops::add(pool, host, &me, &create("feature/x")).expect_err("ref locked");
        }),
    ];
    for (name, run) in ways {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let hand = hand_checkout(&fixture, "by-hand");
        fs::write(hand.join("wip.txt"), "x").expect("wip");
        drop(dx_test_git::git_ok(&hand, &hand, &["add", "wip.txt"]));
        let unmounted = hand.with_file_name("unmounted");
        fs::rename(&hand, &unmounted).expect("unmount");
        run(&pool, &host);
        fs::rename(&unmounted, &hand).expect("mount");
        assert_eq!(
            dx_test_git::git(&hand, &hand, &["diff", "--cached", "--name-only"]).as_deref(),
            Ok("wip.txt"),
            "{name}"
        );
    }
}

#[cfg(unix)]
mod unreadable {
    use super::*;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;

    fn set_mode(dir: &Path, mode: u32) {
        fs::set_permissions(dir, Permissions::from_mode(mode)).expect("mode");
    }

    #[test]
    fn a_checkout_that_cannot_be_read_keeps_its_bases() {
        if dx_test_scratch::running_as_root() {
            return;
        }
        for (name, _age, cleanup) in CLEANUPS {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let (host, root) = host_with_root(&fixture);
            let denied = fixture.cache.with_file_name("denied");
            let checkout = denied.join("checkout");
            fs::create_dir_all(checkout.join(".git")).expect("checkout");
            let kept = orphan_base(&host, &root, "kept", &checkout);
            let orphan = orphan_base(&host, &root, "orphan", &fixture.cache.join("gone"));
            let build = source_build(&fixture, "denied", &checkout);
            set_mode(&denied, 0o000);
            cleanup(&pool, &host);
            set_mode(&denied, 0o755);
            assert!(!emptied(&kept), "{name}");
            assert!(!emptied(&build), "{name}");
            assert!(emptied(&orphan), "{name}");
        }
    }
}
