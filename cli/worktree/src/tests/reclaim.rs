use crate::host::Host as _;
use crate::host::{DiskSpace, Server};
use crate::ops::PruneCache;
use crate::ops::PruneKeptBase;
use crate::ops::{self, State};
use core::sync::atomic::Ordering;
use core::time::Duration;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use super::*;

#[test]
fn a_gone_holder_does_not_let_another_session_release_before_it_is_reclaimable() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    fs::write(added.path.join("a.txt"), "dirty\n").expect("dirty");
    let refused =
        ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect_err("not yours");
    assert_eq!(refused.code, "slot_leased");
    assert_eq!(
        refused.message,
        format!(
            "slot {} is leased to session s1 pid 10 (gone); only that holder can release it unless it is reclaimable, or pass --force",
            added.slot
        )
    );
    drop(dx_test_git::git_ok(
        &added.path,
        &added.path,
        &["checkout", "--quiet", "--", "a.txt"],
    ));
    let _unused52 =
        ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect("reclaimable");
}

#[test]
fn add_keeps_a_reclaimable_slot_whose_holder_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let _unused56 = three_free_slots(&pool, &host, &me);
    host.live(20);
    let other = who("s2", 20);
    let held = ops::add(&pool, &host, &other, &create("feature/h")).expect("h");
    host.kill(20);
    host.advance(ops::STOP_GRACE_SECS);
    assert!(pool.record(held.slot).is_some_and(|reader| reader.held));
    host.live(10);
    let _unused57 = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert!(held.path.exists());
    assert!(pool.record(held.slot).is_some_and(|reader| reader.held));
}

#[test]
fn a_dead_holder_with_a_clean_pushed_tree_is_reclaimed_after_the_quiet_period() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Reclaimable);
    assert_eq!(slot_one(&listing).reason, None);
    assert_eq!(
        slot_one(&listing).holder.as_deref(),
        Some("session s1 pid 10 (gone)")
    );
    host.serve(70, &first.path);
    let second = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect("second");
    assert_eq!(second.slot, 1);
    assert!(!second.reused);
    assert_eq!(second.base, None);
    assert_eq!(
        dx_test_git::git_ok(&second.path, &second.path, &["branch", "--show-current"]),
        "feature/a"
    );
    assert_eq!(host.shutdown_paths(), vec![first.path]);
    let after = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&after).state, State::Held);
    assert_eq!(
        slot_one(&after).holder.as_deref(),
        Some("session s2 pid 20")
    );
}

#[test]
fn a_slot_with_a_process_working_in_it_is_not_reclaimed() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    host.occupy(&first.path.join("cli"));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    let _refusal =
        ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("branch is held");
    let other = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("other");
    assert_ne!(other.slot, 1);
    host.vacate();
    let vacated = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&vacated).state, State::Reclaimable);
}

#[test]
fn a_slot_with_a_running_dx_command_is_not_reclaimed_or_released() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    let running = run_dx_in(&pool, 1);
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert!(slot_one(&listing).busy);
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("busy");
    assert_eq!(refused.code, "branch_held");
    let mut forced = existing("feature/a");
    forced.force = true;
    let forced_refusal = ops::add(&pool, &host, &who("s2", 20), &forced).expect_err("busy");
    assert_eq!(forced_refusal.code, "slot_busy");
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
    for force in [false, true] {
        let release_refusal =
            ops::release(&pool, &host, &who("s2", 20), &first.path, force).expect_err("busy");
        assert_eq!(release_refusal.code, "slot_busy");
        assert_eq!(
            release_refusal.message,
            format!(
                "slot {} at {} is running a dx command; wait for it to finish",
                first.slot,
                first.path.display()
            )
        );
    }
    assert_eq!(
        dx_test_git::git_ok(&first.path, &first.path, &["branch", "--show-current"]),
        "feature/a"
    );
    host.advance(ops::STOP_GRACE_SECS);
    drop(running);
    let third = ops::add(&pool, &host, &who("s2", 20), &create("feature/c")).expect("third");
    assert_eq!(third.slot, 1);
    assert_eq!(
        dx_test_git::git_ok(&third.path, &third.path, &["branch", "--show-current"]),
        "feature/c"
    );
}

#[test]
fn low_disk_still_reuses_the_newest_free_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused91 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    host.advance(10);
    let _unused92 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let newest = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(newest.slot, right_value.slot, "most recently used first");
    let _unused93 = ops::release(&pool, &host, &me, &newest.path, true).expect("release c");
    host.script_space(&[DiskSpace::new(19 * GIB, 400 * GIB)]);
    let warm = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(
        warm.slot, right_value.slot,
        "the warmest slot first, low disk or not"
    );
}

#[test]
fn low_disk_add_leases_the_warmest_slot_and_drops_other_free_bases_oldest_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let mut slots = Vec::new();
    for branch in ["feature/a", "feature/b", "feature/c", "feature/e"] {
        slots.push(ops::add(&pool, &host, &me, &create(branch)).expect("add"));
    }
    let mut bases = Vec::new();
    for slot in &slots {
        let _unused94 = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
        host.advance(10);
        bases.push(output_base(&roots, &format!("s{}", slot.slot), &slot.path));
    }
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
    host.script_space(&[LOW, LOW, LOW, LOW, OK, OK]);
    let held = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(
        held.slot, slots[3].slot,
        "most recently used free slot first"
    );
    assert!(emptied(&orphan));
    assert!(emptied(&bases[0]));
    assert!(emptied(&bases[1]));
    assert!(!emptied(&bases[2]), "reclaim stops once disk recovers");
    assert!(!emptied(&bases[3]), "the leased slot keeps its base");
    let warnings: Vec<&ops::Warning> = held
        .warnings
        .iter()
        .filter(|warning| warning.code == "disk_low")
        .collect();
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0].message,
        format!(
            "low disk at {}: 5.0 GiB free; removed 1 orphaned output base(s) and the output bases of free slot(s) {}, {}; 50.0 GiB free now",
            pool.base.display(),
            slots[0].slot,
            slots[1].slot
        )
    );
}

#[test]
fn add_refuses_disk_full_after_reclaim() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused95 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    let records = pool.records().len();
    host.script_disk(&fixture.cache, FULL);
    let error = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("full");
    assert_eq!(error.code, "disk_full");
    assert_eq!(
        error.message,
        format!(
            "disk full: 512.0 MiB free at {}; cannot check out feature/b; free disk space with `dx worktree prune --apply --bases`",
            pool.base.display()
        )
    );
    assert!(emptied(&base), "reclaim ran before the refusal");
    assert_eq!(pool.records().len(), records, "no slot record is left");
    assert!(
        !pool
            .slot_path(u32::try_from(records).expect("records") + 1)
            .exists()
    );
}

#[test]
fn low_disk_add_keeps_the_base_of_the_slot_it_leases() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused96 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[LOW]);
    let shutdowns = host.shutdown_count();
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(right_value.slot, left_value.slot);
    assert!(!emptied(&base), "the leased slot keeps its output base");
    assert_eq!(host.shutdown_count(), shutdowns, "its server is left alone");
    let warnings: Vec<&ops::Warning> = right_value
        .warnings
        .iter()
        .filter(|warning| warning.code == "disk_low")
        .collect();
    assert_eq!(warnings.len(), 1, "{:?}", right_value.warnings);
    assert_eq!(
        warnings[0].message,
        format!(
            "low disk at {}: 5.0 GiB free; nothing to reclaim; run dx worktree prune --apply",
            pool.base.display()
        )
    );
}

#[test]
fn full_disk_add_drops_the_leased_slot_base_as_a_last_resort() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused97 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[FULL, FULL, FULL, FULL, OK]);
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(right_value.slot, left_value.slot);
    assert!(emptied(&base), "the reused slot's base made room");
    let warnings: Vec<&ops::Warning> = right_value
        .warnings
        .iter()
        .filter(|warning| warning.code == "disk_low")
        .collect();
    assert_eq!(warnings.len(), 1, "{:?}", right_value.warnings);
    assert_eq!(
        warnings[0].message,
        format!(
            "low disk at {}: 512.0 MiB free; nothing to reclaim; disk full: 512.0 MiB free; removed the output bases of slot {}, which this lease reuses; 50.0 GiB free now",
            pool.base.display(),
            left_value.slot
        )
    );
}

#[test]
fn low_disk_reclaim_keeps_a_free_slot_base_whose_server_will_not_stop() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused101 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.serve(83, &left_value.path);
    host.stubborn(83);
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low disk");
    assert_eq!(host.shutdown_paths(), vec![left_value.path]);
    assert!(!emptied(&base), "a base with a running server stays");
    assert!(reclaimed.skipped, "the skip is reported");
    assert_eq!(
        reclaimed.warning.message,
        format!(
            "low disk at {}: 5.0 GiB free; nothing to reclaim; kept the output bases of free slot(s) {} (server would not stop); run dx worktree prune --apply",
            pool.base.display(),
            left_value.slot
        )
    );
}

#[test]
fn full_disk_add_keeps_the_reused_slot_base_while_its_server_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused102 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.serve(84, &left_value.path);
    host.stubborn(84);
    host.script_space(&[FULL, FULL, FULL, FULL, OK]);
    let err = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("full");
    assert_eq!(err.code, "disk_full");
    assert!(!emptied(&base));
}

#[test]
fn add_reuses_own_held_branch_on_full_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.script_disk(&fixture.cache, FULL);
    let again = ops::add(&pool, &host, &me, &create("feature/a")).expect("reuse");
    assert!(again.reused);
    assert_eq!(again.slot, left_value.slot);
}

#[test]
fn full_small_disk_reclaims_free_slot_base_before_refusing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused103 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_disk(&fixture.cache, TINY_FULL);
    let error = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("full");
    assert_eq!(error.code, "disk_full");
    assert!(emptied(&base), "reclaim ran on a full disk over 10% free");
}

#[test]
fn full_small_disk_with_nothing_to_reclaim_refuses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.script_disk(&fixture.cache, TINY_FULL);
    let error = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect_err("full");
    assert_eq!(error.code, "disk_full");
}

#[test]
fn prune_bases_lists_free_bases_lru_on_plenty_of_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.script_disk(&fixture.cache, OK);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let held = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let _unused104 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    host.advance(10);
    let _unused105 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let base_a = output_base(&roots, "a", &left_value.path);
    let base_b = output_base(&roots, "b", &right_value.path);
    let base_held = output_base(&roots, "c", &held.path);
    let plain = ops::prune(&pool, &host, false, false, None).expect("plain");
    assert!(plain.plan.bases.is_empty(), "no bases without --bases");
    let dry = ops::prune(&pool, &host, false, true, None).expect("dry");
    let dirs: Vec<&PathBuf> = dry.plan.bases.iter().map(|base| &base.dir).collect();
    assert_eq!(dirs, vec![&base_b, &base_a], "least recently used first");
    assert!(
        !emptied(&base_a) && !emptied(&base_b),
        "a dry run deletes nothing"
    );
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert_eq!(applied.skipped_bases, Vec::<PruneKeptBase>::new());
    assert!(emptied(&base_a) && emptied(&base_b));
    assert!(!emptied(&base_held), "a leased slot keeps its base");
}

#[test]
fn prune_without_bases_skips_caches_on_plenty_of_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _, _) = cache_fixture(&fixture, &host, &pool);
    let plain = ops::prune(&pool, &host, false, false, None).expect("plain");
    assert_eq!(plain.plan.caches, Vec::<PruneCache>::new());
    assert!(plain.plan.is_empty());
    assert!(cache.exists());
}

#[test]
fn prune_lists_caches_on_low_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _, _) = cache_fixture(&fixture, &host, &pool);
    host.script_disk(&cache, LOW);
    let plain = ops::prune(&pool, &host, false, false, None).expect("plain");
    assert_eq!(plain.plan.caches.len(), 1);
    assert_eq!(plain.plan.caches[0].path, cache);
}

#[test]
fn reclaim_keeps_the_workspace_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused111 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    host.advance(10);
    let _unused112 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_a = output_base(&roots, "a", &left_value.path);
    let base_b = output_base(&roots, "b", &right_value.path);
    host.script_space(&[LOW, LOW, LOW, OK]);
    let message = crate::reclaim_for_build_with(&left_value.path, &fixture.cache, &host)
        .expect("a reclaim message");
    assert!(
        !emptied(&base_a),
        "the workspace being built keeps its base"
    );
    assert!(emptied(&base_b));
    assert_eq!(
        message,
        format!(
            "low disk at {}: 5.0 GiB free; removed the output bases of free slot(s) {}; 50.0 GiB free now",
            pool.base.display(),
            right_value.slot
        )
    );
}

#[test]
fn reclaim_for_build_skips_plenty_or_unknown_disk() {
    let fixture = Fixture::new();
    let _pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
    host.script_space(&[OK]);
    assert_eq!(
        crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    host.script_space(&[]);
    assert_eq!(
        crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 0);
    assert!(!emptied(&orphan));
}

#[test]
fn reclaim_for_build_without_a_pool_drops_orphans_and_creates_no_pool() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.main.join("gone"));
    host.script_space(&[LOW, LOW, OK]);
    let message = crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert_eq!(
        message,
        format!(
            "low disk at {}: 5.0 GiB free; removed 1 orphaned output base(s); 50.0 GiB free now",
            fixture.cache.display()
        )
    );
    assert!(emptied(&orphan));
    assert!(!fixture.cache.exists());
    assert!(host.root_scans.load(Ordering::SeqCst) >= 1);
}

#[test]
fn low_disk_reclaim_drops_install_bases_no_server_uses() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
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
    host.script_space(&[LOW, LOW, OK]);
    let message = crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert_eq!(
        message,
        format!(
            "low disk at {}: 5.0 GiB free; removed 1 unused install base(s); 50.0 GiB free now",
            fixture.cache.display()
        )
    );
    assert!(!stale.exists());
    assert!(used.exists());
    assert!(
        fresh.exists(),
        "an install base touched within the hour stays"
    );
}

#[test]
fn reclaim_for_build_without_a_pool_keeps_orphans_a_server_uses() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let gone = fixture.main.join("gone");
    let orphan = orphan_base(&host, &roots, "orphan", &gone);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(gone),
        output_base: Some(orphan.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.script_space(&[LOW]);
    assert_eq!(
        crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert!(!emptied(&orphan));
    assert!(!fixture.cache.exists());
}

#[test]
fn reclaim_for_build_without_a_pool_skips_plenty_or_unknown_disk() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.main.join("gone"));
    host.script_space(&[OK]);
    assert_eq!(
        crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    host.script_space(&[]);
    assert_eq!(
        crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 0);
    assert!(!emptied(&orphan));
    assert!(!fixture.cache.exists());
}

#[test]
fn reclaim_for_build_without_a_pool_keeps_the_workspace_base() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let roots = fixture
        .main
        .parent()
        .expect("parent")
        .join("unpooled-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let own = output_base(&roots, "own", &fixture.main);
    host.script_space(&[LOW]);
    assert_eq!(
        crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert!(!emptied(&own));
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 1);
}

#[test]
fn reclaim_for_build_is_quiet_when_nothing_is_reclaimed() {
    let fixture = Fixture::new();
    let _pool = fixture.pool();
    let host = FakeHost::new();
    host.script_space(&[LOW]);
    assert_eq!(
        crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host),
        None
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 1);
}

#[test]
fn reclaim_for_build_reports_a_removed_free_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused113 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[LOW, LOW, LOW, OK]);
    let message = crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert_eq!(
        message,
        format!(
            "low disk at {}: 5.0 GiB free; removed the output bases of free slot(s) {}; 50.0 GiB free now",
            pool.base.display(),
            left_value.slot
        )
    );
    assert!(emptied(&base));
}

#[test]
fn plenty_of_disk_reclaims_nothing_and_takes_no_lock() {
    let fixture = Fixture::new();
    let mut pool = fixture.pool();
    pool.lock_wait = Duration::from_millis(200);
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
    let _held = pool.lock().expect("lock");
    host.script_space(&[OK]);
    assert_eq!(
        ops::reclaim_if_low(&pool, &host, None).expect("plenty"),
        None
    );
    host.script_space(&[]);
    assert_eq!(
        ops::reclaim_if_low(&pool, &host, None).expect("unknown"),
        None,
        "an unknown free space is not low"
    );
    host.script_space(&[DiskSpace::new(10 * GIB, 50 * GIB)]);
    assert_eq!(
        ops::reclaim_if_low(&pool, &host, None).expect("small disk"),
        None,
        "under 20 GiB but over 10% free is not low"
    );
    assert_eq!(host.root_scans.load(Ordering::SeqCst), 0);
    assert!(!emptied(&orphan));
}

#[test]
fn low_disk_keeps_orphan_bases_a_server_still_uses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(fixture.cache.join("gone")),
        output_base: Some(orphan.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("warning");
    assert!(!emptied(&orphan));
    assert!(!reclaimed.removed);
    assert_eq!(
        reclaimed.warning.message,
        format!(
            "low disk at {}: 5.0 GiB free; nothing to reclaim; run dx worktree prune --apply",
            pool.base.display()
        )
    );
}

#[test]
fn release_on_low_disk_drops_the_least_recently_used_free_base_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let ch = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let base_c = output_base(&roots, "c", &ch.path);
    let _unused114 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_b = output_base(&roots, "b", &right_value.path);
    host.advance(10);
    let _unused115 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let base_a = output_base(&roots, "a", &left_value.path);
    host.advance(10);
    host.serve(71, &right_value.path);
    host.serve(72, &ch.path);
    host.script_space(&[LOW, LOW, OK]);
    let released = ops::release(&pool, &host, &me, &ch.path, true).expect("release c");
    assert!(emptied(&base_b));
    assert!(!emptied(&base_a));
    assert!(emptied(&base_c), "release drops the base of its own slot");
    assert_eq!(
        host.shutdown_paths(),
        vec![ch.path, right_value.path.clone()]
    );
    assert_eq!(released.warnings.len(), 1);
    assert_eq!(released.warnings[0].code, "disk_low");
    assert_eq!(
        released.warnings[0].message,
        format!(
            "low disk at {}: 5.0 GiB free; removed the output bases of free slot(s) {}; 50.0 GiB free now",
            pool.base.display(),
            right_value.slot
        )
    );
}

#[test]
fn low_disk_on_another_output_root_reclaims_bases_on_that_root() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused116 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    let orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&roots, ROOT_LOW);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("warning");
    assert!(emptied(&orphan));
    assert!(emptied(&base));
    assert!(reclaimed.removed);
    assert_eq!(
        reclaimed.warning.message,
        format!(
            "low disk at {}: 3.0 GiB free; removed 1 orphaned output base(s) and the output bases of free slot(s) {}; 3.0 GiB free now; run dx worktree prune --apply",
            roots.display(),
            left_value.slot
        )
    );
}

#[test]
fn low_disk_on_another_output_root_keeps_bases_on_a_root_with_room() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let low = fixture.cache.join("bazel-root");
    let roomy = fixture.cache.join("bazel-other");
    host.roots.lock().expect("roots").push(low.clone());
    host.roots.lock().expect("roots").push(roomy.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused117 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    host.advance(10);
    let _unused118 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_a = output_base(&roomy, "a", &left_value.path);
    let base_b = output_base(&low, "b", &right_value.path);
    let orphan_low = orphan_base(&host, &low, "orphan", &fixture.cache.join("gone"));
    let orphan_roomy = orphan_base(&host, &roomy, "orphan", &fixture.cache.join("gone2"));
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&low, ROOT_LOW);
    host.script_disk(&roomy, OK);
    host.serve(73, &right_value.path);
    let shutdowns = host.shutdown_count();
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("warning");
    assert!(emptied(&orphan_low));
    assert!(!emptied(&orphan_roomy));
    assert!(emptied(&base_b));
    assert!(!emptied(&base_a), "a base on a disk with room stays");
    assert_eq!(host.shutdown_count(), shutdowns + 1);
    assert_eq!(
        reclaimed.warning.message,
        format!(
            "low disk at {}: 3.0 GiB free; removed 1 orphaned output base(s) and the output bases of free slot(s) {}; 3.0 GiB free now; run dx worktree prune --apply",
            low.display(),
            right_value.slot
        )
    );
}

#[test]
fn low_disk_on_another_output_root_lists_only_its_free_bases_in_prune() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let low = fixture.cache.join("bazel-root");
    let roomy = fixture.cache.join("bazel-other");
    host.roots.lock().expect("roots").push(low.clone());
    host.roots.lock().expect("roots").push(roomy.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused119 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let _unused120 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_a = output_base(&low, "a", &left_value.path);
    let _unused121 = output_base(&roomy, "b", &right_value.path);
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&low, ROOT_LOW);
    host.script_disk(&roomy, OK);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1, "{:?}", plan.bases);
    assert_eq!(plan.bases[0].dir, base_a);
    assert_eq!(plan.bases[0].owner, ops::BaseOwner::Slot(left_value.slot));
}

#[test]
fn low_disk_on_another_output_root_reclaims_before_a_build() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused122 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_disk(&fixture.cache, OK);
    host.script_disk(&roots, ROOT_LOW);
    let message = crate::reclaim_for_build_with(&fixture.main, &fixture.cache, &host)
        .expect("a reclaim message");
    assert_eq!(
        message,
        format!(
            "low disk at {}: 3.0 GiB free; removed the output bases of free slot(s) {}; 3.0 GiB free now; run dx worktree prune --apply",
            roots.display(),
            left_value.slot
        )
    );
    assert!(emptied(&base));
}

#[test]
fn prune_reclaims_output_bases_of_removed_claude_worktree_checkouts() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    let live = fixture.cache.join("repo with space/.claude/worktrees/live");
    let gone = fixture.cache.join("repo with space/.claude/worktrees/gone");
    fs::create_dir_all(&live).expect("live");
    for (name, workspace) in [("live", &live), ("gone", &gone)] {
        let base = roots.join(name);
        fs::create_dir_all(base.join("external")).expect("base");
        fs::write(
            base.join("DO_NOT_BUILD_HERE"),
            format!("{}\r\n", workspace.display()),
        )
        .expect("marker");
        fs::write(base.join("lock"), "").expect("lock");
        host.build_in(&base);
    }
    host.advance(DAY);
    host.roots.lock().expect("roots").push(roots.clone());
    let served = output_base(&roots, "served", &fixture.cache.join("served"));
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: None,
        output_base: Some(served.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.bases.len(), 1);
    assert_eq!(plan.bases[0].dir, roots.join("gone"));
    assert_eq!(plan.bases[0].workspace, gone);
    assert_eq!(plan.bases[0].owner, ops::BaseOwner::Orphan);
    assert_eq!(plan.kept_bases.len(), 1);
    assert_eq!(plan.kept_bases[0].dir, served);
    assert_eq!(plan.kept_bases[0].reason, "server");
    let _unused130 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(emptied(&roots.join("gone")));
    assert!(!emptied(&roots.join("live")));
    assert!(!emptied(&served));
}

#[test]
fn list_skips_disk_unless_asked() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let roots = fixture.cache.join("bazel-root");
    let base = roots.join("aaa");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        added.path.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let hand = hand_checkout(&fixture, "by-hand");
    host.disk_calls.lock().expect("disk").clear();
    let scans = host.root_scans.load(Ordering::SeqCst);

    let quick = ops::list(&pool, &host, false).expect("list");
    assert!(host.disk_paths().is_empty(), "list runs no du by default");
    assert_eq!(host.root_scans.load(Ordering::SeqCst), scans);
    assert_eq!(quick.rows.len(), 2);
    assert!(quick.rows.iter().all(|row| row.disk_bytes.is_none()));
    assert_eq!(quick.disk_bytes, None);

    let measured = ops::list(&pool, &host, true).expect("list --disk");
    let paths = host.disk_paths();
    assert!(paths.contains(&added.path));
    assert!(paths.contains(&base));
    assert!(paths.contains(&hand));
    let slot = measured
        .rows
        .iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("slot row");
    assert_eq!(slot.disk_bytes, Some(8192), "slot plus its output base");
    let external = measured
        .rows
        .iter()
        .find(|row| row.state == State::External)
        .expect("external row");
    assert_eq!(external.disk_bytes, Some(4096));
    assert_eq!(measured.disk_bytes, Some(8192));
}

#[test]
fn list_reports_the_shared_disk_cache_size_with_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let cache = fixture.cache.join("dx").join("disk-cache");
    *host.disk_cache.lock().expect("disk cache") = Some(cache.clone());
    assert_eq!(
        ops::list(&pool, &host, false)
            .expect("list")
            .disk_cache_bytes,
        None
    );
    assert_eq!(
        ops::list(&pool, &host, true)
            .expect("list")
            .disk_cache_bytes,
        Some(0)
    );
    fs::create_dir_all(&cache).expect("cache dir");
    host.disk_calls.lock().expect("disk").clear();
    assert_eq!(
        ops::list(&pool, &host, true)
            .expect("list")
            .disk_cache_bytes,
        Some(4096)
    );
    assert!(host.disk_paths().contains(&cache));
    *host.disk_cache.lock().expect("disk cache") = None;
    assert_eq!(
        ops::list(&pool, &host, true)
            .expect("list")
            .disk_cache_bytes,
        Some(0)
    );
}

#[test]
fn list_reports_memory_servers_and_free_cache_disk() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let servers = vec![
        Server::new(7, 3 * GIB, Some(PathBuf::from("/elsewhere")), None, None),
        Server::new(8, GIB, None, None, None),
    ];
    host.servers
        .lock()
        .expect("servers")
        .extend(servers.clone());
    *host.memory.lock().expect("memory") = (Some(30 * GIB), Some(12 * GIB));
    host.disks
        .lock()
        .expect("disks")
        .push((pool.base.clone(), DiskSpace::new(40 * GIB, 400 * GIB)));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(
        listing.capacity,
        ops::Capacity::new(Some(40 * GIB), Some(12 * GIB), Some(30 * GIB), servers)
    );
    assert_eq!(listing.capacity.servers_rss_bytes(), 4 * GIB);
    *host.memory.lock().expect("memory") = (None, None);
    host.disks.lock().expect("disks").clear();
    let blind = ops::capacity(&pool, &host, Vec::new());
    assert_eq!(blind, ops::Capacity::default());
}

#[test]
fn disk_cache_bytes_is_zero_for_a_missing_directory_and_measured_otherwise() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    let cache = fixture.cache.join("dx").join("disk-cache");
    *host.disk_cache.lock().expect("disk cache") = Some(cache.clone());
    assert_eq!(ops::disk_cache_bytes(&host).expect("bytes"), 0);
    fs::create_dir_all(&cache).expect("cache dir");
    assert_eq!(ops::disk_cache_bytes(&host).expect("bytes"), 4096);
}

#[test]
fn prune_lists_downloads_unused_for_30_days_and_apply_deletes_them() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let old = download(&roots, "old", &[("file", STALE)]);
    let recent = download(&roots, "recent", &[("file", host.now() - 29 * DAY)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.downloads.len(), 1);
    assert_eq!(plan.downloads[0].cache, downloads_of(&roots));
    assert_eq!(plan.downloads[0].bytes, 10);
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    assert_eq!(plan.bytes(), 10);
    assert!(!plan.is_empty());
    let pruned = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert_eq!(entry_dirs(&pruned.plan), vec![old.clone()]);
    assert!(!old.exists());
    assert!(recent.exists(), "a download used within 30 days stays");
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
}

#[test]
fn prune_download_age_moves_the_download_cutoff() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let week = download(&roots, "week", &[("file", host.now() - 8 * DAY)]);
    let fresh = download(&roots, "fresh", &[("file", host.now() - 2 * DAY)]);
    let stale = download(&roots, "stale", &[("file", STALE)]);
    let default = ops::prune(&pool, &host, false, false, None).expect("default");
    assert_eq!(entry_dirs(&default.plan), vec![stale.clone()]);
    let dry = ops::prune(&pool, &host, false, false, Some(7)).expect("dry");
    let mut listed = entry_dirs(&dry.plan);
    listed.sort();
    let mut want = vec![week.clone(), stale.clone()];
    want.sort();
    assert_eq!(listed, want);
    assert!(week.exists() && stale.exists(), "a dry run deletes nothing");
    let applied = ops::prune(&pool, &host, true, false, Some(7)).expect("apply");
    assert_eq!(applied.plan.downloads[0].bytes, 20);
    assert!(!week.exists() && !stale.exists());
    assert!(fresh.exists(), "a download used within 7 days stays");
}

#[test]
fn prune_apply_keeps_download_touched_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let old = download(&roots, "old", &[("file", STALE)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    set_time(&old.join("file"), host.now());
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.used_downloads, vec![old.clone()]);
    assert!(old.join("file").exists());
}

#[test]
fn download_with_a_fresh_tmp_file_is_not_stale() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let now = host.now();
    let writing = download(&roots, "writing", &[("file", STALE), ("tmp-1", now)]);
    let reading = download(&roots, "reading", &[("file", STALE), ("id-x", now)]);
    fs::create_dir_all(downloads_of(&roots).join("sha256").join("empty")).expect("empty");
    assert!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .is_empty()
    );
    let _unused242 = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(writing.join("file").exists());
    assert!(reading.join("file").exists());
    assert!(downloads_of(&roots).join("sha256").join("empty").exists());
}

#[test]
fn reclaim_drops_stale_downloads_before_free_slot_bases() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused243 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    let oldest = download(&roots, "zzz", &[("file", STALE)]);
    let older = download(&roots, "aaa", &[("file", STALE + DAY)]);
    let recent = download(&roots, "new", &[("file", host.now())]);
    host.script_space(&[LOW, LOW, OK]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low");
    assert!(reclaimed.removed);
    assert!(
        !oldest.exists(),
        "the least recently used download goes first"
    );
    assert!(older.exists(), "reclaim stops once disk recovers");
    assert!(recent.exists());
    assert!(!emptied(&base), "the free slot keeps its output base");
    assert_eq!(
        reclaimed.warning.message,
        format!(
            "low disk at {}: 5.0 GiB free; removed 1 repository cache download(s); 50.0 GiB free now",
            pool.base.display()
        )
    );
}

#[test]
fn missing_output_root_is_not_read_as_a_low_ancestor_disk() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    host.roots
        .lock()
        .expect("roots")
        .push(fixture.cache.join("no-such-root"));
    host.script_space(&[OK, DiskSpace::new(GIB, 50 * GIB)]);
    assert_eq!(ops::low_disk(&host, &fixture.cache), None);
}

#[test]
fn low_disk_reclaim_holds_the_slot_gate_while_it_deletes_a_free_slot_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    let base = output_base(&roots, "a", &added.path);
    host.serve(83, &added.path);
    host.script_space(&[LOW]);
    probe_gate(&host, &pool, added.slot);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low disk");
    assert!(reclaimed.removed, "{}", reclaimed.warning.message);
    assert!(emptied(&base));
    assert_eq!(probed(&host), vec![true, true]);
}
