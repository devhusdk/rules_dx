use super::configs::{STALE_CONFIG_SECS, stale_configs};
use super::host::{Host as _, OutputBase};
use super::ops;
use super::pool::Pool;
use crate::tests::*;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    dx_os_sys::fs::link_dir(target, link)
}

fn set_age(path: &Path, now: u64, age: u64) {
    let when = UNIX_EPOCH + Duration::from_secs(now.saturating_sub(age));
    dx_test_scratch::set_modified(path, when).expect("set mtime");
}

fn config(base: &Path, name: &str, now: u64, age: u64) -> PathBuf {
    let dir = base.join("execroot/_main/bazel-out").join(name);
    let file = dir.join("bin/pkg/out.txt");
    dx_testing::write(&file, "x");
    for path in [file.as_path(), &dir.join("bin/pkg"), &dir.join("bin"), &dir] {
        set_age(path, now, age);
    }
    dir
}

fn slot_base(fixture: &Fixture, host: &FakeHost, slot: &Path, name: &str) -> PathBuf {
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    output_base(&roots, name, slot)
}

fn held_slot(pool: &Pool, host: &FakeHost, branch: &str) -> (u32, PathBuf) {
    host.live(10);
    let added = ops::add(pool, host, &who("s1", 10), &create(branch)).expect("add");
    (added.slot, added.path)
}

fn link_bin(slot: &Path, base: &Path, name: &str) {
    symlink(
        &base.join("execroot/_main/bazel-out").join(name).join("bin"),
        &slot.join("bazel-bin"),
    )
    .expect("bazel-bin");
}

#[test]
fn only_configs_no_link_names_and_untouched_for_three_days_are_stale() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let now = host.now();
    let old = STALE_CONFIG_SECS + DAY;
    let workspace = fixture.main.clone();
    let base = output_base(&fixture.cache.join("root"), "base", &workspace);
    let linked = config(&base, "k8-fastbuild", now, old);
    let stale = config(&base, "k8-fastbuild-ST-0123", now, old);
    let fresh = config(&base, "k8-fastbuild-ST-4567", now, old);
    set_age(&fresh.join("bin/pkg/out.txt"), now, DAY);
    let recent = config(&base, "k8-opt-exec-ST-89ab", now, STALE_CONFIG_SECS - 60);
    let _tmp = config(&base, "_tmp", now, old);
    link_bin(&workspace, &base, "k8-fastbuild");
    let output = OutputBase {
        dir: base,
        workspace,
    };
    assert_eq!(stale_configs(&output, now), [stale]);
    assert!(linked.exists() && fresh.exists() && recent.exists());
}

#[test]
fn a_link_through_another_path_to_the_output_base_still_protects_its_config() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let now = host.now();
    let old = STALE_CONFIG_SECS + DAY;
    let base = output_base(&fixture.cache.join("root"), "base", &fixture.main);
    let _linked = config(&base, "k8-fastbuild", now, old);
    let alias = fixture.cache.join("alias");
    symlink(&base, &alias).expect("alias");
    link_bin(&fixture.main, &alias, "k8-fastbuild");
    let output = OutputBase {
        dir: base,
        workspace: fixture.main,
    };
    assert_eq!(stale_configs(&output, now), Vec::<PathBuf>::new());
}

fn read_only(path: &Path) {
    let mut permissions = std::fs::metadata(path).expect("entry").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions).expect("read-only");
    dx_test_scratch::obey_permissions();
}

#[test]
fn prune_lists_and_deletes_stale_configs_of_a_held_slot() {
    prune_lists_and_deletes_stale_configs(|_| {});
}

#[test]
fn prune_lists_and_deletes_read_only_stale_configs_of_a_held_slot() {
    prune_lists_and_deletes_stale_configs(read_only);
}

fn prune_lists_and_deletes_stale_configs(lock: impl Fn(&Path)) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path) = held_slot(&pool, &host, "feature/a");
    let base = slot_base(&fixture, &host, &path, "own");
    let now = host.now();
    let old = STALE_CONFIG_SECS + DAY;
    let linked = config(&base, "k8-fastbuild", now, old);
    let stale = config(&base, "k8-fastbuild-ST-0123", now, old);
    link_bin(&path, &base, "k8-fastbuild");
    for entry in [
        stale.join("bin/pkg/out.txt"),
        stale.join("bin/pkg"),
        stale.join("bin"),
        stale.clone(),
    ] {
        lock(&entry);
    }
    let listed = ops::prune(&pool, &host, false, false, None).expect("plan");
    let rows: Vec<(&Path, ops::BaseOwner)> = listed
        .plan
        .bases
        .iter()
        .map(|row| (row.dir.as_path(), row.owner))
        .collect();
    assert_eq!(rows, [(stale.as_path(), ops::BaseOwner::Config(slot))]);
    assert!(stale.exists(), "listing deletes nothing");
    let pruned = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(
        pruned.skipped_bases.is_empty(),
        "{:?}",
        pruned.skipped_bases
    );
    assert!(!stale.exists());
    assert!(linked.exists());
}

#[test]
fn prune_keeps_stale_configs_while_the_slot_runs_a_server_or_servers_are_unknown() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (_slot, path) = held_slot(&pool, &host, "feature/a");
    let base = slot_base(&fixture, &host, &path, "own");
    let stale = config(
        &base,
        "k8-fastbuild-ST-0123",
        host.now(),
        2 * STALE_CONFIG_SECS,
    );
    host.serve(7, &path);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(pruned.plan.bases.is_empty(), "{:?}", pruned.plan.bases);
    assert!(stale.exists());
    host.servers.lock().expect("servers").clear();
    host.ps_missing
        .store(true, core::sync::atomic::Ordering::SeqCst);
    let blind = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(blind.plan.bases.is_empty(), "{:?}", blind.plan.bases);
    assert!(stale.exists());
}

#[test]
fn prune_keeps_a_stale_config_while_another_process_uses_its_output_base() {
    prune_keeps_a_stale_config_of_a_base_in_use(FakeHost::occupy);
}

#[test]
fn prune_in_a_container_keeps_a_stale_config_of_a_server_it_cannot_see() {
    prune_keeps_a_stale_config_of_a_base_in_use(|host, base| {
        host.contained
            .store(true, core::sync::atomic::Ordering::SeqCst);
        name_a_server(base);
    });
}

fn prune_keeps_a_stale_config_of_a_base_in_use(take: impl Fn(&FakeHost, &Path)) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path) = held_slot(&pool, &host, "feature/a");
    let base = slot_base(&fixture, &host, &path, "own");
    let stale = config(
        &base,
        "k8-fastbuild-ST-0123",
        host.now(),
        2 * STALE_CONFIG_SECS,
    );
    take(&host, &base);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("apply");
    let kept: Vec<_> = pruned
        .skipped_bases
        .iter()
        .map(|kept| (kept.owner, kept.reason))
        .collect();
    assert_eq!(kept, [(ops::BaseOwner::Config(slot), "server")]);
    assert!(stale.exists());
}

#[test]
fn prune_skips_a_config_written_to_after_it_was_listed() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path) = held_slot(&pool, &host, "feature/a");
    let base = slot_base(&fixture, &host, &path, "own");
    let now = host.now();
    let stale = config(&base, "k8-fastbuild-ST-0123", now, 2 * STALE_CONFIG_SECS);
    let plan = ops::prune(&pool, &host, false, false, None).expect("plan");
    assert_eq!(plan.plan.bases.len(), 1, "{:?}", plan.plan.bases);
    set_age(&stale.join("bin/pkg/out.txt"), now, 0);
    let output = OutputBase {
        dir: base,
        workspace: path,
    };
    let lease = pool.lock().expect("lock");
    let applied = ops::prune_apply(&pool, &host, &plan.plan, &lease).expect("apply");
    drop(lease);
    assert_eq!(
        applied
            .skipped_bases
            .iter()
            .map(|kept| (kept.owner, kept.reason))
            .collect::<Vec<_>>(),
        [(ops::BaseOwner::Config(slot), "recent")]
    );
    assert!(stale.exists());
    assert_eq!(stale_configs(&output, now), Vec::<PathBuf>::new());
}

#[test]
fn low_disk_reclaim_drops_stale_configs_of_other_slots_only() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (_left, left_path) = held_slot(&pool, &host, "feature/a");
    let (right, right_path) = held_slot(&pool, &host, "feature/b");
    let left_base = slot_base(&fixture, &host, &left_path, "left");
    let right_base = slot_base(&fixture, &host, &right_path, "right");
    let now = host.now();
    let other = config(
        &left_base,
        "k8-fastbuild-ST-0123",
        now,
        2 * STALE_CONFIG_SECS,
    );
    let building = config(
        &right_base,
        "k8-fastbuild-ST-0123",
        now,
        2 * STALE_CONFIG_SECS,
    );
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, Some(right))
        .expect("reclaim")
        .expect("low disk");
    assert!(
        reclaimed
            .warning
            .message
            .contains("removed 1 stale config dir(s) inside a slot"),
        "{}",
        reclaimed.warning.message
    );
    assert!(!other.exists());
    assert!(building.exists(), "the slot that builds keeps its configs");
}
