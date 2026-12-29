use crate::host::Host as _;
use crate::host::Server;
use crate::ops::PruneExternal;
use crate::ops::PruneKept;
use crate::ops::{self, State};
use crate::pool::Pool;
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_error::code::ErrorCode;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};

use super::*;

#[test]
fn a_slot_removed_with_git_worktree_remove_is_forgotten_and_its_number_reused() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "remove",
            "--force",
            "--force",
            &first.path.to_string_lossy(),
        ],
    ));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(listing.rows.iter().all(|row| row.slot.is_none()));
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("add b");
    assert_eq!(second.slot, 1);
    assert_eq!(
        dx_test_git::git_ok(&second.path, &second.path, &["branch", "--show-current"]),
        "feature/b"
    );
}

#[test]
fn hand_made_checkouts_are_listed_as_external() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = fixture.cache.parent().expect("parent").join("hand");
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "by-hand",
            &hand.to_string_lossy(),
        ],
    ));
    let listing = ops::list(&pool, &host, false).expect("list");
    let row = listing
        .rows
        .iter()
        .find(|row| row.branch.as_deref() == Some("by-hand"))
        .expect("hand row");
    assert_eq!(row.state, State::External);
    assert_eq!(row.slot, None);
    let detached = detached_checkout(&fixture, "by-hand-detached", "HEAD");
    let detached_listing = ops::list(&pool, &host, false).expect("list");
    let detached_row = detached_listing
        .rows
        .iter()
        .find(|detached_row| detached_row.path == detached)
        .expect("detached row");
    assert_eq!(detached_row.branch, None);
    assert_eq!(detached_row.state, State::External);
    assert_eq!(detached_row.slot, None);
    assert_eq!(ops::path_of(&pool, "by-hand").expect("path"), hand);
    let refused =
        ops::add(&pool, &host, &who("s1", 10), &existing("by-hand")).expect_err("checked out");
    assert_eq!(refused.code, ErrorCode::BranchHeld);
    assert!(refused.message.contains("cd "), "{}", refused.message);
    assert!(
        refused.message.ends_with("or pick another branch"),
        "{}",
        refused.message
    );
}

#[test]
fn release_removes_a_clean_pushed_external_worktree() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    ));
    host.serve(74, &hand);
    let released =
        ops::release(&pool, &host, &who("s1", 10), &hand, false).expect("release external");
    assert!(released.removed);
    assert_eq!(released.slot, None);
    assert_eq!(released.branch.as_deref(), Some("by-hand"));
    assert!(!hand.exists());
    assert_eq!(host.shutdown_count(), 1);
    assert_eq!(host.servers(), Vec::<Server>::new());
    assert!(
        !dx_test_git::git_ok(&fixture.main, &fixture.main, &["worktree", "list"])
            .contains("by-hand")
    );
    assert!(
        dx_test_git::git_ok(
            &fixture.main,
            &fixture.main,
            &["branch", "--list", "by-hand"]
        )
        .contains("by-hand")
    );
}

#[test]
fn release_reports_busy_when_an_external_worktree_cannot_be_deleted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    ));
    host.stick(&hand);
    let refused = ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("busy");
    assert_eq!(refused.code, ErrorCode::Busy);
    assert!(hand.exists());
}

#[test]
fn release_refuses_a_dirty_or_unpushed_external_worktree_until_forced() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let hand = hand_checkout(&fixture, "by-hand");
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    ));
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let dirty = ops::release(&pool, &host, &me, &hand, false).expect_err("dirty");
    assert_eq!(dirty.code, ErrorCode::DirtySlot);
    assert!(hand.exists());
    fs::remove_file(hand.join("wip.txt")).expect("clean");
    fs::write(hand.join("b.txt"), "y").expect("b");
    dx_test_git::commit_all(&hand, &hand, "local");
    let ahead = ops::release(&pool, &host, &me, &hand, false).expect_err("unpushed");
    assert_eq!(ahead.code, ErrorCode::UnpushedCommits);
    assert!(hand.exists());
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let _unused192 = ops::release(&pool, &host, &me, &hand, true).expect("forced");
    assert!(!hand.exists());
}

#[test]
fn release_looks_up_an_external_worktree_only_under_the_pool_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let mut impatient = pool.clone();
    impatient.lock_wait = Duration::ZERO;
    let host = FakeHost::new();
    let hand = fixture.main.with_file_name("by-hand");
    let refusal = |from: &Pool| {
        ops::release(from, &host, &who("s1", 10), &hand, false)
            .expect_err("no such worktree")
            .code
    };
    let lock = pool.lock().expect("lock");
    assert_eq!(refusal(&impatient), ErrorCode::PoolBusy);
    drop(lock);
    assert_eq!(refusal(&pool), ErrorCode::NotASlot);
}

#[test]
fn release_rechecks_an_external_worktree_after_taking_the_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    ));
    *host.edit_on_scan.lock().expect("edit") = Some(hand.join("late.txt"));
    let dirty = ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("dirty");
    assert_eq!(dirty.code, ErrorCode::DirtySlot);
    assert!(hand.join("late.txt").exists());
}

#[test]
fn prune_removes_clean_external_worktrees_on_merged_branches_only() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let merged = hand_checkout(&fixture, "merged");
    fs::write(merged.join("m.txt"), "m").expect("m");
    merge_into_main(&fixture, &merged);
    let fresh = hand_checkout(&fixture, "fresh");
    let locked = hand_checkout(&fixture, "locked-merged");
    let serving = hand_checkout(&fixture, "serving-merged");
    for hand in [&locked, &serving] {
        drop(dx_test_git::git_ok(
            hand,
            hand,
            &["push", "--quiet", "-u", "origin", "HEAD"],
        ));
    }
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["worktree", "lock", &locked.to_string_lossy()],
    ));
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 1,
        workspace: Some(serving.clone()),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let open = hand_checkout(&fixture, "open");
    let dirty = hand_checkout(&fixture, "dirty-merged");
    fs::write(open.join("c.txt"), "z").expect("c");
    dx_test_git::commit_all(&open, &open, "open work");
    drop(dx_test_git::git_ok(
        &open,
        &open,
        &["push", "--quiet", "-u", "origin", "open"],
    ));
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    let roots = fixture.cache.join("bazel-root");
    let base = bazel_dir(&roots, "merged-base");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        merged.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let paths: Vec<&PathBuf> = plan.externals.iter().map(|item| &item.path).collect();
    assert_eq!(paths, vec![&merged]);
    assert!(merged.exists());
    for (path, reason) in [
        (&fresh, "local"),
        (&open, "unmerged"),
        (&dirty, "dirty"),
        (&locked, "locked"),
        (&serving, "server"),
    ] {
        assert_eq!(kept_reason(&plan, path), Some(reason), "{}", path.display());
    }
    assert_eq!(plan.kept_externals.len(), 5);
    let _unused206 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!merged.exists());
    assert!(emptied(&base));
    assert!(open.exists());
    assert!(dirty.exists());
    assert!(fresh.exists());
    assert!(locked.exists());
    assert!(serving.exists());
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .externals,
        Vec::<PruneExternal>::new()
    );
}

#[test]
fn prune_removes_external_worktrees_whose_upstream_branch_was_deleted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = hand_checkout(&fixture, "topic");
    fs::write(hand.join("t.txt"), "t").expect("t");
    dx_test_git::commit_all(&hand, &hand, "topic");
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "topic"],
    ));
    drop(dx_test_git::git_ok(
        &hand,
        &hand,
        &["push", "--quiet", "origin", "topic:kept"],
    ));
    let follower = tracking_checkout(&fixture, "follower", "origin/topic");
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .externals,
        Vec::<PruneExternal>::new()
    );
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "--delete", "topic"],
    ));
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "--prune", "origin"],
    ));
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    assert_eq!(plan.externals[0].path, hand);
    assert!(follower.exists());
}

#[test]
fn prune_lists_detached_external_worktrees_as_removable_or_kept() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let old = detached_checkout(&fixture, "old", "origin/main");
    let fresh = detached_checkout(&fixture, "fresh", "origin/main");
    let ahead = detached_checkout(&fixture, "ahead", "origin/main");
    fs::write(ahead.join("a2.txt"), "a").expect("a2");
    dx_test_git::commit_all(&ahead, &ahead, "local");
    let side = detached_checkout(&fixture, "side", "origin/main");
    fs::write(side.join("s.txt"), "s").expect("s");
    dx_test_git::commit_all(&side, &side, "side");
    drop(dx_test_git::git_ok(
        &side,
        &side,
        &["push", "--quiet", "origin", "HEAD:refs/heads/side"],
    ));
    let dirty = detached_checkout(&fixture, "dirty", "origin/main");
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    let roots = fixture.cache.join("bazel-root");
    let base = bazel_dir(&roots, "old-base");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        old.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let two_days_ago = host.now() - 2 * 24 * 60 * 60;
    for checkout in [&old, &ahead, &side, &dirty] {
        age_checkout(checkout, two_days_ago);
    }
    age_checkout(&fresh, host.now() - 60 * 60);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1, "{plan:?}");
    assert_eq!(plan.externals[0].path, old);
    assert_eq!(plan.externals[0].branch, None);
    for (path, reason) in [
        (&fresh, "recent"),
        (&ahead, "unpushed"),
        (&side, "unmerged"),
        (&dirty, "dirty"),
    ] {
        assert_eq!(kept_reason(&plan, path), Some(reason), "{}", path.display());
    }
    assert!(plan.kept_externals.iter().all(|item| item.branch.is_none()));
    let _unused220 =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!old.exists());
    assert!(emptied(&base));
    for path in [&fresh, &ahead, &side, &dirty] {
        assert!(path.exists(), "{}", path.display());
    }
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .externals,
        Vec::<PruneExternal>::new()
    );
}

#[test]
fn prune_apply_keeps_external_worktree_that_turns_dirty_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert!(hand.join("wip.txt").exists());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].path, hand);
    assert_eq!(kept[0].branch.as_deref(), Some("topic"));
    assert_eq!(kept[0].reason, "dirty");
}

#[test]
fn prune_apply_keeps_external_worktree_that_gains_a_commit_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    fs::write(hand.join("late.txt"), "l").expect("late");
    dx_test_git::commit_all(&hand, &hand, "late");
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert!(hand.join("late.txt").exists());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "unpushed");
}

#[test]
fn prune_apply_keeps_external_worktree_that_starts_a_server_after_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 1,
        workspace: Some(hand.clone()),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert!(hand.exists());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "server");
}

#[test]
fn prune_apply_removes_external_worktree_still_clean_at_apply() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    assert_eq!(kept, Vec::<PruneKept>::new());
    assert!(!hand.exists());
}

#[test]
fn prune_apply_keeps_an_external_worktree_it_cannot_delete() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    host.stick(&hand);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.kept.len(), 1);
    assert_eq!(pruned.kept[0].reason, "cannot delete: stuck");
    assert_eq!(pruned.plan.externals, Vec::<PruneExternal>::new());
    assert_eq!(pruned.plan.bytes(), 0);
}

#[test]
fn prune_apply_still_removes_other_bases_of_an_external_worktree_with_a_stuck_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let hand = upstream_deleted_checkout(&fixture);
    let stuck = output_base(&roots, "aaa", &hand);
    let freed = output_base(&roots, "bbb", &hand);
    host.stick(&stuck);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.kept.len(), 1);
    assert_eq!(pruned.kept[0].reason, "cannot delete: stuck");
    assert!(!hand.exists());
    assert!(!emptied(&stuck));
    assert!(emptied(&freed), "the other base is still removed");
}

fn assert_prune_keeps(blocker: Blocker, reason: &str) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1, "{blocker:?}");
    block(&host, &hand, blocker);
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    let reasons: Vec<(&Path, &str)> = kept
        .iter()
        .map(|item| (item.path.as_path(), item.reason.as_ref()))
        .collect();
    assert_eq!(reasons, vec![(hand.as_path(), reason)], "{blocker:?}");
    assert!(hand.join("t.txt").exists(), "{blocker:?}");
}

fn assert_release_keeps(blocker: Blocker, force: bool, code: ErrorCode) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    block(&host, &hand, blocker);
    let refused = ops::release(&pool, &host, &who("s1", 10), &hand, force).expect_err("kept");
    assert_eq!(refused.code, code, "{blocker:?}");
    assert!(hand.join("t.txt").exists(), "{blocker:?}");
}

#[test]
fn prune_keeps_an_external_worktree_with_work_in_it() {
    for (blocker, reason) in [
        (Blocker::Dirty, "dirty"),
        (Blocker::Ignored, "ignored files"),
        (Blocker::NoGit, "no checkout"),
        (Blocker::Operation, "operation in progress"),
        (Blocker::Unpushed, "unpushed"),
    ] {
        assert_prune_keeps(blocker, reason);
    }
}

#[test]
fn release_keeps_an_external_worktree_with_work_in_it() {
    for (blocker, code) in [
        (Blocker::Dirty, ErrorCode::DirtySlot),
        (Blocker::Ignored, ErrorCode::IgnoredFiles),
        (Blocker::NoGit, ErrorCode::NotACheckout),
        (Blocker::Operation, ErrorCode::OperationInProgress),
        (Blocker::Unpushed, ErrorCode::UnpushedCommits),
    ] {
        assert_release_keeps(blocker, false, code);
    }
}

#[test]
fn prune_keeps_an_external_worktree_on_a_branch_touched_within_the_grace_period() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let admin = PathBuf::from(
        dx_test_git::git_ok(&hand, &hand, &["rev-parse", "--absolute-git-dir"]).trim(),
    );
    let removable = |seen: &FakeHost| {
        ops::prune_plan(&pool, seen, ops::Trigger::LowDisk)
            .expect("plan")
            .externals
            .len()
    };
    assert_eq!(removable(&host), 1);
    for touched in [
        hand.join("t.txt"),
        admin.join("index"),
        admin.join("logs/HEAD"),
    ] {
        let before = fs::metadata(&touched)
            .expect("meta")
            .modified()
            .expect("mtime");
        set_time(&touched, host.now() - 60);
        let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
        assert_eq!(
            kept_reason(&plan, &hand),
            Some("recent"),
            "{}",
            touched.display()
        );
        File::options()
            .write(true)
            .open(&touched)
            .expect("open")
            .set_modified(before)
            .expect("restore");
        assert_eq!(removable(&host), 1, "{}", touched.display());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn prune_keeps_an_external_worktree_with_a_recent_file_whose_name_is_not_utf8() {
    let fixture = Fixture::new();
    let name = odd_file(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = || ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan().externals.len(), 1);
    set_time(&hand.join(&name), host.now() - 60);
    assert_eq!(kept_reason(&plan(), &hand), Some("recent"));
}

#[test]
fn prune_keeps_an_external_worktree_that_turns_dirty_while_its_server_stops() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.externals.len(), 1);
    host.ps_missing.store(true, Ordering::SeqCst);
    let wip = hand.join("wip.txt");
    *host.on_shutdown.lock().expect("hook") = Some(Box::new(move || {
        fs::write(wip, "x").expect("wip");
    }));
    let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
        .expect("apply")
        .kept;
    let reasons: Vec<&str> = kept.iter().map(|item| item.reason.as_ref()).collect();
    assert_eq!(reasons, vec!["dirty"]);
    assert!(hand.join("wip.txt").exists());
}

#[test]
fn prune_keeps_an_external_worktree_in_use_or_in_doubt() {
    for blocker in [Blocker::Occupied, Blocker::Doubtful, Blocker::Blind] {
        assert_prune_keeps(blocker, "in use");
    }
}

#[test]
fn release_keeps_an_external_worktree_in_use_or_in_doubt() {
    for blocker in [Blocker::Occupied, Blocker::Doubtful, Blocker::Blind] {
        assert_release_keeps(blocker, true, ErrorCode::Busy);
    }
}
