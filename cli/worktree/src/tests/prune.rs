use crate::host::Host as _;
use crate::host::Server;
use crate::ops;
use crate::ops::PruneBase;
use crate::ops::PruneCache;
use crate::ops::PruneExternal;
use crate::ops::PruneKeptBase;
use crate::ops::PruneSkippedCache;
use crate::ops::PruneSkippedSlot;
use alloc::sync::Arc;
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_error::code::ErrorCode;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::thread;
use std::time::SystemTime;

use super::*;

const STUCK: &str = "cannot delete: stuck";

#[test]
fn prune_apply_clears_a_held_lease_whose_directory_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let _unused39 = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(added.slot).is_none());
}

#[test]
fn prune_bases_apply_skips_busy_and_server_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused106 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    let base = output_base(&roots, "aaa", &slot.path);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.stubborn(42);
    let pruned = ops::prune(&pool, &host, true, true, None).expect("prune");
    assert_eq!(pruned.skipped_bases.len(), 1);
    assert_eq!(pruned.skipped_bases[0].reason, "server");
    assert!(!emptied(&base));
}

#[test]
fn prune_bases_does_not_double_count_stale_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused107 = output_base(&roots, "aaa", &slot.path);
    let _unused108 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    host.advance(31 * 24 * 60 * 60);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.slots.len(), 1);
    assert!(plan.bases.is_empty(), "{:?}", plan.bases);
}

#[test]
fn prune_bases_lists_tagged_caches_of_free_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, held, _) = cache_fixture(&fixture, &host, &pool);
    let dry = ops::prune(&pool, &host, false, true, None).expect("dry");
    let dirs: Vec<&PathBuf> = dry.plan.caches.iter().map(|entry| &entry.path).collect();
    assert_eq!(dirs, vec![&cache]);
    assert!(cache.exists(), "a dry run deletes nothing");
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_caches, Vec::<PruneSkippedCache>::new());
    assert!(!cache.exists());
    assert!(held.exists(), "a leased slot keeps its cache");
}

#[test]
fn prune_apply_skips_cache_of_held_and_busy_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, held, path) = cache_fixture(&fixture, &host, &pool);
    let slot = pool.slot_of(&path).expect("slot");
    let held_slot = pool.slot_of(held.parent().and_then(Path::parent).expect("held slot"));
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    let lock = pool.lock().expect("lock");
    let mut forged = plan;
    forged.caches.push(PruneCache {
        slot: held_slot.expect("held slot number"),
        path: held.clone(),
        bytes: 0,
    });
    let _busy = run_dx_in(&pool, slot);
    let applied = ops::prune_apply(&pool, &host, &forged, &lock).expect("apply");
    let reasons: Vec<&str> = applied
        .skipped_caches
        .iter()
        .map(|ch| ch.reason.as_ref())
        .collect();
    assert_eq!(reasons, vec!["busy", "held"]);
    assert!(cache.exists() && held.exists());
}

#[test]
fn prune_does_not_double_count_cache_of_idle_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (_, _, _) = cache_fixture(&fixture, &host, &pool);
    host.advance(31 * 24 * 60 * 60);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.slots.len(), 1);
    assert!(plan.caches.is_empty(), "{:?}", plan.caches);
}

#[test]
fn a_reused_slot_keeps_its_output_base_and_prune_deletes_orphaned_ones() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    let kept = bazel_dir(&roots, "aaa");
    let orphan = bazel_dir(&roots, "bbb");
    fs::create_dir_all(&kept).expect("kept");
    host.roots.lock().expect("roots").push(roots);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    fs::create_dir_all(orphan.join("external")).expect("orphan");
    fs::write(orphan.join("external").join("fetched"), "x").expect("fetched");
    fs::write(
        orphan.join("DO_NOT_BUILD_HERE"),
        fixture.cache.join("gone").to_string_lossy().as_bytes(),
    )
    .expect("orphan marker");
    fs::write(orphan.join("lock"), "").expect("lock");
    host.build_in(&orphan);
    host.advance(DAY);
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        first.path.to_string_lossy().as_bytes(),
    )
    .expect("kept marker");
    fs::write(kept.join("lock"), "").expect("lock");
    let _unused125 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::create_dir_all(&kept).expect("kept again");
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        first.path.to_string_lossy().as_bytes(),
    )
    .expect("kept marker again");
    fs::write(kept.join("lock"), "").expect("lock");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(
        second.path, first.path,
        "the same path keeps the output base"
    );
    assert!(!emptied(&kept));
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1);
    assert_eq!(plan.bases[0].dir, orphan);
    assert!(
        host.disk_paths().contains(&orphan),
        "prune measures disk use"
    );
    let _unused126 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(emptied(&orphan));
    assert!(!emptied(&kept));
    let _unused127 = ops::release(&pool, &host, &me, &second.path, true).expect("release b");
    host.advance(31 * DAY);
    let later_plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let _unused128 = ops::prune_apply(&pool, &host, &later_plan, &pool.lock().expect("lock"))
        .expect("apply slots");
    assert!(!second.path.exists());
    assert!(emptied(&kept), "the slot's output base goes with it");
}

#[test]
fn prune_apply_reports_a_free_slot_base_whose_server_will_not_stop_as_skipped() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.script_space(&[OK]);
    let _unused129 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    let base = output_base(&roots, "aaa", &slot.path);
    host.script_space(&[LOW]);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path.clone()),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.stubborn(42);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.skipped_bases.len(), 1);
    assert_eq!(pruned.skipped_bases[0].dir, base);
    assert_eq!(pruned.skipped_bases[0].reason, "server");
    assert_eq!(
        pruned.skipped_bases[0].owner,
        ops::BaseOwner::Slot(slot.slot)
    );
    assert_eq!(pruned.plan.bases, Vec::<PruneBase>::new());
    assert_eq!(pruned.plan.bytes(), 0);
    assert!(!emptied(&base));
}

#[test]
fn prune_apply_deletes_nothing_when_the_pool_lock_is_held_elsewhere() {
    let fixture = Fixture::new();
    let mut pool = fixture.pool();
    pool.lock_wait = Duration::ZERO;
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused131 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    host.advance(31 * DAY);
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .slots
            .len(),
        1
    );
    let measured = host.disk_paths().len();
    let _held = pool.lock().expect("lock");
    let refused = ops::prune(&pool, &host, true, false, None);
    assert_eq!(refused.expect_err("busy").code, ErrorCode::PoolBusy);
    assert!(first.path.exists());
    assert_eq!(
        host.disk_paths().len(),
        measured,
        "planning waits for the pool lock"
    );
}

#[test]
fn prune_lists_old_free_slots_and_apply_deletes_them() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let ch = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let _unused132 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
    host.advance(31 * DAY);
    let base_c = output_base(&roots, "c", &ch.path);
    host.build_in(&base_c);
    let _unused133 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_b = output_base(&roots, "b", &right_value.path);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert!(
        plan.bases.is_empty(),
        "plenty of disk keeps free slots' bases"
    );
    host.script_space(&[LOW]);
    let later_plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(later_plan.slots.len(), 1);
    assert_eq!(later_plan.slots[0].idle_days, 31);
    assert_eq!(later_plan.bases.len(), 1, "{:?}", later_plan.bases);
    assert_eq!(later_plan.bases[0].dir, base_b);
    assert_eq!(
        later_plan.bases[0].owner,
        ops::BaseOwner::Slot(right_value.slot)
    );
    assert!(left_value.path.exists());
    let _unused134 =
        ops::prune_apply(&pool, &host, &later_plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!left_value.path.exists());
    assert!(emptied(&base_b));
    assert!(
        right_value.path.exists(),
        "the free slot stays warm without its output base"
    );
    assert!(!emptied(&base_c), "a held slot keeps its output base");
    let slots: Vec<u32> = pool.records().iter().map(|record| record.slot).collect();
    assert_eq!(slots, vec![right_value.slot, ch.slot]);
    host.script_space(&[OK]);
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
}

#[test]
fn prune_keeps_unpushed_branch_created_from_the_default_branch() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let fresh = tracking_checkout(&fixture, "fresh", "origin/main");
    assert_eq!(
        dx_test_git::git_ok(
            &fixture.main,
            &fixture.main,
            &["for-each-ref", "--format=%(upstream)", "refs/heads/fresh"]
        ),
        "refs/remotes/origin/main"
    );
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals, Vec::<PruneExternal>::new());
    assert_eq!(kept_reason(&plan, &fresh), Some("local"));
    let _unused214 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(fresh.exists());
}

#[test]
fn prune_apply_reports_a_slot_it_cannot_delete() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.skipped_slots.len(), 1);
    assert_eq!(pruned.skipped_slots[0].slot, slot.slot);
    assert_eq!(pruned.skipped_slots[0].reason, STUCK);
    assert!(pruned.plan.slots.is_empty(), "a skipped slot is not pruned");
    assert_eq!(pruned.plan.bytes(), 0);
    let record = pool.record(slot.slot).expect("the record stays");
    assert!(record.health.broken && !record.held);
    let next = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(next.slots.len(), 1, "the next prune finds it again");
    host.unstick();
    let pruned_again = ops::prune(&pool, &host, true, false, None).expect("prune again");
    assert_eq!(pruned_again.skipped_slots, Vec::<PruneSkippedSlot>::new());
    assert_eq!(pruned_again.plan.slots.len(), 1);
    assert!(!path.exists());
    assert!(pool.record(slot.slot).is_none());
}

#[test]
fn prune_apply_prunes_a_slot_and_skips_its_stuck_output_base_as_orphaned() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&base);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.skipped_slots, Vec::<PruneSkippedSlot>::new());
    assert_eq!(pruned.plan.slots.len(), 1);
    assert_eq!(pruned.plan.bytes(), 4096, "the stuck base is not counted");
    assert_eq!(pruned.skipped_bases.len(), 1);
    assert_eq!(pruned.skipped_bases[0].dir, base);
    assert_eq!(pruned.skipped_bases[0].owner, ops::BaseOwner::Orphan);
    assert_eq!(pruned.skipped_bases[0].reason, STUCK);
    assert!(!path.exists());
    assert!(pool.record(slot.slot).is_none());
    assert!(!emptied(&base));
    let next = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(next.bases.len(), 1, "the base is an orphan now");
    assert_eq!(next.bases[0].dir, base);
}

#[test]
fn prune_apply_reports_stuck_bases_as_undeletable() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let orphan = orphan_base(&host, &roots, "bbb", &fixture.cache.join("gone"));
    let _unused231 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    let owned = output_base(&roots, "aaa", &slot.path);
    host.stick(&owned);
    host.stick(&orphan);
    let pruned = ops::prune(&pool, &host, true, true, None).expect("prune");
    assert_eq!(pruned.skipped_bases.len(), 2);
    assert!(pruned.skipped_bases.iter().all(|base| base.reason == STUCK));
    assert!(
        pruned
            .skipped_bases
            .iter()
            .any(|base| base.owner == ops::BaseOwner::Orphan)
    );
    assert_eq!(pruned.plan.bases, Vec::<PruneBase>::new());
    assert_eq!(pruned.plan.bytes(), 0);
    assert!(!emptied(&owned) && !emptied(&orphan));
}

#[test]
fn prune_apply_skips_a_slot_taken_after_the_plan_as_held() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.slots.len(), 1);
    let taken = ops::add(&pool, &host, &who("s2", 11), &create("feature/b")).expect("take");
    assert_eq!(taken.slot, slot.slot);
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.skipped_slots.len(), 1);
    assert_eq!(applied.skipped_slots[0].reason, "held");
    assert!(path.exists());
}

#[test]
fn prune_never_touches_repo_contents_cache() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let contents = roots
        .join("cache")
        .join("repos")
        .join("v1")
        .join("contents")
        .join("abc");
    fs::create_dir_all(&contents).expect("contents");
    fs::write(contents.join("file"), "x").expect("file");
    set_time(&contents.join("file"), STALE);
    let old = download(&roots, "old", &[("file", STALE)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    host.script_space(&[LOW]);
    let _unused244 = ops::reclaim_if_low(&pool, &host, None).expect("reclaim");
    assert!(!old.exists());
    assert!(contents.join("file").exists());
    host.script_space(&[OK]);
    let _unused245 = download(&roots, "again", &[("file", STALE)]);
    let _unused246 = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(!downloads_of(&roots).join("sha256").join("again").exists());
    assert!(contents.join("file").exists());
}

#[test]
fn prune_apply_removes_a_free_base_with_read_only_entries() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let base = fixture.cache.join("bazel-root").join("ro-base");
    host.roots
        .lock()
        .expect("roots")
        .push(base.parent().expect("root").to_path_buf());
    let dir = base.join("ro");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("f"), "x").expect("file");
    for entry in [dir.join("f"), dir.clone()] {
        let mut permissions = fs::metadata(&entry).expect("entry").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&entry, permissions).expect("read-only");
    }
    dx_test_scratch::obey_permissions();
    let _unused251 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    dx_process::remove_tree(&base).expect("removed");
    assert!(!base.exists());
}

#[test]
fn prune_removes_an_orphaned_output_base_and_keeps_one_a_server_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone-a"));
    let live = orphan_base(&host, &roots, "live", &fixture.cache.join("gone-b"));
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 0,
        workspace: None,
        output_base: Some(live.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(emptied(&orphan));
    assert!(live.exists());
}

#[test]
fn prune_drops_source_builds_of_gone_checkouts_and_lists_live_ones_with_bases() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let sources = fixture.cache.parent().expect("root").join("source");
    let build = |key: &str, checkout: &Path| {
        let dir = sources.join(key);
        fs::create_dir_all(dir.join("src")).expect("src");
        fs::write(dir.join("checkout"), checkout.to_string_lossy().as_bytes()).expect("checkout");
        let base = output_base(&roots, key, &dir.join("src"));
        (dir, base)
    };
    let (live, live_base) = build("live", &fixture.main);
    let gone_checkout = fixture.cache.join("gone");
    let (stale, stale_base) = build("stale", &gone_checkout);
    let (running, running_base) = build("running", &gone_checkout);
    let lock = File::create(running.join("lock")).expect("lock");
    lock.lock().expect("hold lock");

    let low = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let listed: Vec<(&Path, ops::BaseOwner)> = low
        .bases
        .iter()
        .map(|base| (base.dir.as_path(), base.owner))
        .collect();
    assert_eq!(
        listed,
        [
            (stale_base.as_path(), ops::BaseOwner::Source),
            (stale.as_path(), ops::BaseOwner::Source),
        ]
    );
    let on_demand = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert!(on_demand.bases.iter().any(|base| base.dir == live_base));

    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(emptied(&stale) && emptied(&stale_base));
    assert!(!emptied(&live) && !emptied(&live_base));
    assert!(!emptied(&running) && !emptied(&running_base));
    let next = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(
        next.bases,
        [],
        "an emptied source build is not listed again"
    );
}

#[test]
fn prune_removes_install_bases_no_server_uses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let stale = install_base(&roots, "stale");
    let used = install_base(&roots, "used");
    let fresh = install_base_at(&roots, "fresh", SystemTime::now());
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 0,
        workspace: None,
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: Some(used.clone()),
    });
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1, "{:?}", plan.bases);
    assert_eq!(plan.bases[0].owner, ops::BaseOwner::Install);
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!stale.exists());
    assert!(used.exists());
    assert!(
        fresh.exists(),
        "an install base touched within the hour stays"
    );
}

#[test]
fn prune_keeps_every_install_base_when_a_server_does_not_name_its_own() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let stale = install_base(&roots, "stale");
    host.serve(7, &fixture.cache.join("somewhere"));
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(stale.exists());
}

#[test]
fn prune_releases_a_clean_slot_whose_holder_is_gone_and_keeps_a_live_one() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (gone, gone_base) = held_slot_with_base(&fixture, &host, &pool, "feature/gone", "s1", 10);
    let (live, live_base) = held_slot_with_base(&fixture, &host, &pool, "feature/live", "s2", 20);
    let (dirty, dirty_base) =
        held_slot_with_base(&fixture, &host, &pool, "feature/dirty", "s3", 30);
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    host.serve(42, &gone);
    host.kill(10);
    host.kill(30);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.build_in(&live_base);
    host.script_server(42, Some(true), Some(0), 0);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    let released: Vec<&PathBuf> = pruned.plan.releases.iter().map(|slot| &slot.path).collect();
    assert_eq!(released, vec![&gone]);
    assert!(
        pool.record(pool.slot_of(&gone).expect("slot"))
            .is_some_and(|record| !record.held)
    );
    assert!(
        host.servers().is_empty(),
        "the released slot's server is stopped"
    );
    assert!(
        emptied(&gone_base),
        "the released slot's output base is removed"
    );
    for (path, base) in [(&live, &live_base), (&dirty, &dirty_base)] {
        assert!(
            pool.record(pool.slot_of(path).expect("slot"))
                .is_some_and(|record| record.held)
        );
        assert!(!emptied(base));
    }
}

#[test]
fn prune_says_why_a_slot_could_not_be_released() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let lock = crate::git::admin_dir(&slot)
        .expect("git dir")
        .join("HEAD.lock");
    fs::write(lock, "").expect("lock");
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.plan.releases, Vec::new());
    assert_eq!(pruned.skipped_slots.len(), 1);
    assert!(
        pruned.skipped_slots[0].reason.contains("HEAD"),
        "{}",
        pruned.skipped_slots[0].reason
    );
}

#[test]
fn prune_releases_an_idle_slot_and_keeps_one_whose_server_ran_recently() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (idle, idle_base) = held_slot_with_base(&fixture, &host, &pool, "feature/idle", "s1", 10);
    let (busy, busy_base) = held_slot_with_base(&fixture, &host, &pool, "feature/busy", "s2", 20);
    host.serve(21, &busy);
    host.kill(10);
    host.kill(20);
    host.advance(9 * 60 * 60);
    host.script_server(21, Some(false), Some(host.now() - 60), 0);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), vec![idle]);
    assert!(emptied(&idle_base));
    assert!(
        !emptied(&busy_base),
        "a slot whose server ran a minute ago stays"
    );
    assert!(slot_held(&pool, &busy));
}

#[test]
fn prune_keeps_an_idle_slot_while_its_holder_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/ci", "s1", 10);
    host.advance(9 * 60 * 60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(!emptied(&base));
    host.kill(10);
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&later), vec![path]);
    assert!(emptied(&base));
}

#[test]
fn prune_releases_a_live_holders_slot_unused_for_25_hours_with_no_process_in_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let held = run_dx_at(&pool, &host, &path);
    finish_dx_at(&host, held);
    host.advance(25 * 60 * 60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), vec![path.clone()]);
    assert_eq!(pruned.plan.releases[0].idle_hours, 24);
    assert!(!slot_held(&pool, &path));
    assert!(emptied(&base));
}

#[test]
fn prune_keeps_a_live_holders_slot_unused_for_23_hours() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let held = run_dx_at(&pool, &host, &path);
    finish_dx_at(&host, held);
    host.advance(23 * 60 * 60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(!emptied(&base));
}

#[test]
fn prune_keeps_a_live_holders_old_slot_while_a_process_is_in_it_or_the_scan_cannot_tell() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.advance(25 * 60 * 60);
    host.blind.store(true, Ordering::SeqCst);
    let blind = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&blind), Vec::<PathBuf>::new());
    host.blind.store(false, Ordering::SeqCst);
    host.occupy(&path.join("sub"));
    let occupied = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&occupied), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn prune_dry_run_lists_the_releases_without_applying_them() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (gone, base) = held_slot_with_base(&fixture, &host, &pool, "feature/gone", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let pruned = ops::prune(&pool, &host, false, false, None).expect("plan");
    assert_eq!(pruned.plan.releases.len(), 1);
    assert_eq!(pruned.plan.releases[0].path, gone);
    assert_eq!(pruned.plan.releases[0].idle_hours, 8);
    assert!(!emptied(&base));
    assert!(
        pool.record(pool.slot_of(&gone).expect("slot"))
            .is_some_and(|record| record.held)
    );
}

#[test]
fn prune_keeps_a_slot_built_recently_after_its_server_exited() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.build_in(&base);
    host.advance(ops::STOP_GRACE_SECS);
    assert_eq!(host.servers().len(), 0);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(!emptied(&base));
}

#[test]
fn a_dx_command_in_a_slot_counts_as_activity_for_prune() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS * 2);
    let held = run_dx_at(&pool, &host, &path);
    finish_dx_at(&host, held);
    host.advance(ops::RELEASE_IDLE_SECS - 1);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    host.advance(1);
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&later), vec![path]);
}

#[test]
fn prune_holds_the_slot_gate_while_it_deletes_a_free_slot_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    let base = output_base(&roots, "a", &added.path);
    host.serve(42, &added.path);
    probe_gate(&host, &pool, added.slot);
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_bases, Vec::<PruneKeptBase>::new());
    assert!(emptied(&base));
    assert_eq!(probed(&host), vec![true, true]);
}

#[test]
fn prune_holds_the_slot_gate_while_it_deletes_a_free_slot_cache() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _held, path) = cache_fixture(&fixture, &host, &pool);
    probe_gate(&host, &pool, pool.slot_of(&path).expect("slot"));
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_caches, Vec::<PruneSkippedCache>::new());
    assert!(!cache.exists());
    assert_eq!(probed(&host), vec![true]);
}

#[test]
fn prune_apply_skips_a_slot_a_dx_command_entered_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(released_paths_of(&plan), vec![path.clone()]);
    let held = run_dx_at(&pool, &host, &path);
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    finish_dx_at(&host, held);
    let skipped: Vec<(PathBuf, &str)> = applied
        .skipped_slots
        .iter()
        .map(|slot| (slot.path.clone(), slot.reason.as_ref()))
        .collect();
    assert_eq!(skipped, vec![(path.clone(), "busy")]);
    assert!(slot_held(&pool, &path));
    assert!(!emptied(&base));
}

#[test]
fn prune_keeps_a_recently_active_slot_whose_short_lived_holder_exited() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::STOP_GRACE_SECS + 1);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    assert!(!emptied(&base));
    host.advance(ops::RELEASE_IDLE_SECS);
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!slot_held(&pool, &path));
    assert_eq!(released_paths(&later), vec![path]);
}

#[test]
fn prune_keeps_an_idle_slot_with_a_process_inside() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.occupy(&path.join("sub"));
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
    host.vacate();
    let later = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&later), vec![path]);
}

#[test]
fn prune_keeps_idle_slots_when_the_host_cannot_see_processes() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.blind.store(true, Ordering::SeqCst);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn prune_keeps_an_idle_slot_with_unpushed_commits() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    fs::write(path.join("b.txt"), "new\n").expect("write");
    dx_test_git::commit_all(&path, &path, "local");
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn prune_apply_rechecks_a_slot_that_changed_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (built, built_base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (dirty, _dirty_base) = held_slot_with_base(&fixture, &host, &pool, "feature/b", "s2", 20);
    let (entered, _entered_base) =
        held_slot_with_base(&fixture, &host, &pool, "feature/c", "s3", 30);
    let (idle, idle_base) = held_slot_with_base(&fixture, &host, &pool, "feature/d", "s4", 40);
    for pid in [10, 20, 30, 40] {
        host.kill(pid);
    }
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    let mut planned: Vec<PathBuf> = plan.releases.iter().map(|slot| slot.path.clone()).collect();
    planned.sort();
    let mut all = vec![built.clone(), dirty.clone(), entered.clone(), idle.clone()];
    all.sort();
    assert_eq!(planned, all);
    host.build_in(&built_base);
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    host.occupy(&entered);
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    let mut skipped: Vec<(PathBuf, &str)> = applied
        .skipped_slots
        .iter()
        .map(|slot| (slot.path.clone(), slot.reason.as_ref()))
        .collect();
    skipped.sort();
    let mut expected = vec![
        (built.clone(), "in use"),
        (dirty.clone(), "in use"),
        (entered.clone(), "in use"),
    ];
    expected.sort();
    assert_eq!(skipped, expected);
    for path in [&built, &dirty, &entered] {
        assert!(slot_held(&pool, path), "{}", path.display());
    }
    assert!(!emptied(&built_base));
    assert!(!slot_held(&pool, &idle));
    assert!(emptied(&idle_base));
}

#[test]
fn prune_apply_skips_a_slot_leased_again_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.releases.len(), 1);
    let mut record = plan.releases[0].record.clone();
    record.session = Some("s9".to_owned());
    pool.write(&record).expect("write");
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.skipped_slots.len(), 1);
    assert_eq!(applied.skipped_slots[0].reason, "leased again");
    assert!(slot_held(&pool, &path));
    assert!(!emptied(&base));
}

#[cfg(target_os = "linux")]
#[test]
fn prune_and_surplus_deletion_count_the_callers_shell_as_live() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (idle, _) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (other, _) = held_slot_with_base(&fixture, &host, &pool, "feature/b", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let shell = shell_in::ShellIn::start(&idle);
    *host.scan_as.lock().expect("scan as") = Some(shell.caller);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!released_paths(&pruned).contains(&idle));
    assert!(slot_held(&pool, &idle));
    host.live(10);
    let me = who("s1", 10);
    for path in [&idle, &other] {
        let _unused = ops::release(&pool, &host, &me, path, true).expect("release");
    }
    host.max_slots.store(1, Ordering::SeqCst);
    let again = ops::add(&pool, &host, &me, &existing("feature/b")).expect("b");
    assert_eq!(again.path, other);
    assert!(
        idle.exists(),
        "the slot the caller's shell sits in is not deleted"
    );
    assert!(pool.record(pool.slot_of(&idle).expect("slot")).is_some());
}

#[test]
fn prune_rescans_each_slot_right_before_deleting_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (first, second) = stale_pair(&pool, &host);
    let occupied = Arc::clone(&host.occupied);
    let entered = vec![first.join("src"), second.join("src")];
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
        occupied.lock().expect("occupied").extend(entered);
    }));
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    let skipped: Vec<&str> = pruned
        .skipped_slots
        .iter()
        .map(|skipped| skipped.reason.as_ref())
        .collect();
    assert_eq!(skipped, vec!["in use"]);
    assert_eq!(
        [&first, &second]
            .iter()
            .filter(|path| path.exists())
            .count(),
        1
    );
}

#[test]
fn prune_releases_no_slot_while_an_unreadable_process_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (first, _) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (second, _) = held_slot_with_base(&fixture, &host, &pool, "feature/b", "s2", 20);
    host.kill(10);
    host.kill(20);
    host.advance(ops::RELEASE_IDLE_SECS);
    host.doubtful.store(true, Ordering::SeqCst);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &first) && slot_held(&pool, &second));
}

#[test]
fn prune_never_deletes_the_base_of_a_slot_an_add_leases_at_the_same_time() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    let base = output_base(&roots, "a", &added.path);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.bases.len(), 1);
    let start = Arc::new(Barrier::new(2));
    let leasing = Arc::clone(&start);
    *host.on_scan.lock().expect("hook") = Some(Box::new(move || {
        let _leasing = leasing.wait();
    }));
    let (applied, leased) = thread::scope(|scope| {
        let pruner = scope.spawn(|| {
            let _ready = start.wait();
            let lock = pool.lock().expect("lock");
            ops::prune_apply(&pool, &host, &plan, &lock).expect("apply")
        });
        let late_add =
            scope.spawn(|| ops::add(&pool, &host, &me, &existing("feature/a")).expect("lease"));
        (
            pruner.join().expect("pruner"),
            late_add.join().expect("adder"),
        )
    });
    assert_eq!(leased.slot, added.slot);
    assert!(slot_held(&pool, &added.path));
    let reasons: Vec<&str> = applied
        .skipped_bases
        .iter()
        .map(|kept| kept.reason.as_ref())
        .collect();
    assert_eq!(reasons, vec!["held"]);
    assert!(!emptied(&base));
}

#[test]
fn prune_lists_and_deletes_the_surplus_slots_add_would_delete() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let slots = three_free_slots(&pool, &host, &me);
    let checked = ops::prune(&pool, &host, false, false, None).expect("check");
    let listed: Vec<u32> = checked.plan.slots.iter().map(|slot| slot.slot).collect();
    assert_eq!(listed, vec![slots[0].slot]);
    assert!(slots[0].path.exists());
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(!slots[0].path.exists());
    assert!(pool.record(slots[0].slot).is_none());
    assert!(slots[1].path.exists());
    assert!(slots[2].path.exists());
}
