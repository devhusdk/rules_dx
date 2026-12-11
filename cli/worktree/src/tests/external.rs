use crate::host::Host as _;
use crate::host::Server;
use crate::ops::PruneExternal;
use crate::ops::PruneKept;
use crate::ops::{self, State};
use core::sync::atomic::Ordering;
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
    let _unused86 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &[
            "worktree",
            "remove",
            "--force",
            "--force",
            &first.path.to_string_lossy(),
        ],
    )
    .unwrap();
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(listing.rows.iter().all(|row| row.slot.is_none()));
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("add b");
    assert_eq!(second.slot, 1);
    assert_eq!(
        dx_test_scratch::git(&second.path, &second.path, &["branch", "--show-current"]).unwrap(),
        "feature/b"
    );
}

#[test]
fn hand_made_checkouts_are_listed_as_external() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = fixture.cache.parent().expect("parent").join("hand");
    let _unused87 = dx_test_scratch::git(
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
    )
    .unwrap();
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
    assert_eq!(refused.code, "branch_held");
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
    let _unused187 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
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
        !dx_test_scratch::git(&fixture.main, &fixture.main, &["worktree", "list"])
            .unwrap()
            .contains("by-hand")
    );
    assert!(
        dx_test_scratch::git(
            &fixture.main,
            &fixture.main,
            &["branch", "--list", "by-hand"]
        )
        .unwrap()
        .contains("by-hand")
    );
}

#[test]
fn release_reports_busy_when_an_external_worktree_cannot_be_deleted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    let _unused188 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
    host.stick(&hand);
    let refused = ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("busy");
    assert_eq!(refused.code, "busy");
    assert!(hand.exists());
}

#[test]
fn release_refuses_a_dirty_or_unpushed_external_worktree_until_forced() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let hand = hand_checkout(&fixture, "by-hand");
    let _unused189 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let dirty = ops::release(&pool, &host, &me, &hand, false).expect_err("dirty");
    assert_eq!(dirty.code, "dirty_slot");
    assert!(hand.exists());
    fs::remove_file(hand.join("wip.txt")).expect("clean");
    fs::write(hand.join("b.txt"), "y").expect("b");
    let _unused190 = dx_test_scratch::git(&hand, &hand, &["add", "."]).unwrap();
    let _unused191 =
        dx_test_scratch::git(&hand, &hand, &["commit", "--quiet", "-m", "local"]).unwrap();
    let ahead = ops::release(&pool, &host, &me, &hand, false).expect_err("unpushed");
    assert_eq!(ahead.code, "unpushed_commits");
    assert!(hand.exists());
    fs::write(hand.join("wip.txt"), "x").expect("wip");
    let _unused192 = ops::release(&pool, &host, &me, &hand, true).expect("forced");
    assert!(!hand.exists());
}

#[test]
fn release_rechecks_an_external_worktree_after_taking_the_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let hand = hand_checkout(&fixture, "by-hand");
    let _unused193 = dx_test_scratch::git(
        &hand,
        &hand,
        &["push", "--quiet", "-u", "origin", "by-hand"],
    )
    .unwrap();
    *host.edit_on_scan.lock().expect("edit") = Some(hand.join("late.txt"));
    let dirty = ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("dirty");
    assert_eq!(dirty.code, "dirty_slot");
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
        let _unused201 =
            dx_test_scratch::git(hand, hand, &["push", "--quiet", "-u", "origin", "HEAD"]).unwrap();
    }
    let _unused202 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["worktree", "lock", &locked.to_string_lossy()],
    )
    .unwrap();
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
    let _unused203 = dx_test_scratch::git(&open, &open, &["add", "."]).unwrap();
    let _unused204 =
        dx_test_scratch::git(&open, &open, &["commit", "--quiet", "-m", "open work"]).unwrap();
    let _unused205 =
        dx_test_scratch::git(&open, &open, &["push", "--quiet", "-u", "origin", "open"]).unwrap();
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    let roots = fixture.cache.join("bazel-root");
    let base = roots.join("merged-base");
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
    assert!(!base.exists());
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
    let _unused207 = dx_test_scratch::git(&hand, &hand, &["add", "."]).unwrap();
    let _unused208 =
        dx_test_scratch::git(&hand, &hand, &["commit", "--quiet", "-m", "topic"]).unwrap();
    let _unused209 =
        dx_test_scratch::git(&hand, &hand, &["push", "--quiet", "-u", "origin", "topic"]).unwrap();
    let _unused210 =
        dx_test_scratch::git(&hand, &hand, &["push", "--quiet", "origin", "topic:kept"]).unwrap();
    let follower = tracking_checkout(&fixture, "follower", "origin/topic");
    assert_eq!(
        ops::prune_plan(&pool, &host, ops::Trigger::LowDisk)
            .expect("plan")
            .externals,
        Vec::<PruneExternal>::new()
    );
    let _unused211 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "--delete", "topic"],
    )
    .unwrap();
    let _unused212 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "--prune", "origin"],
    )
    .unwrap();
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
    let _unused215 = dx_test_scratch::git(&ahead, &ahead, &["add", "."]).unwrap();
    let _unused216 =
        dx_test_scratch::git(&ahead, &ahead, &["commit", "--quiet", "-m", "local"]).unwrap();
    let side = detached_checkout(&fixture, "side", "origin/main");
    fs::write(side.join("s.txt"), "s").expect("s");
    let _unused217 = dx_test_scratch::git(&side, &side, &["add", "."]).unwrap();
    let _unused218 =
        dx_test_scratch::git(&side, &side, &["commit", "--quiet", "-m", "side"]).unwrap();
    let _unused219 = dx_test_scratch::git(
        &side,
        &side,
        &["push", "--quiet", "origin", "HEAD:refs/heads/side"],
    )
    .unwrap();
    let dirty = detached_checkout(&fixture, "dirty", "origin/main");
    fs::write(dirty.join("wip.txt"), "x").expect("wip");
    let roots = fixture.cache.join("bazel-root");
    let base = roots.join("old-base");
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
    assert!(!base.exists());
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
    let _unused227 = dx_test_scratch::git(&hand, &hand, &["add", "."]).unwrap();
    let _unused228 =
        dx_test_scratch::git(&hand, &hand, &["commit", "--quiet", "-m", "late"]).unwrap();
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
fn prune_apply_keeps_a_stuck_external_worktree_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    outlive_grace(&host);
    let hand = upstream_deleted_checkout(&fixture);
    host.stick(&hand);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(pruned.kept.len(), 1);
    assert_eq!(pruned.kept[0].reason, "busy");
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
    assert_eq!(pruned.kept[0].reason, "busy");
    assert!(!hand.exists());
    assert!(stuck.exists());
    assert!(!freed.exists(), "the other base is still removed");
}

#[test]
fn every_external_teardown_keeps_a_worktree_with_work_in_it() {
    let cases = [
        (Blocker::Dirty, "dirty", "dirty_slot"),
        (Blocker::Ignored, "ignored files", "ignored_files"),
        (Blocker::NoGit, "no checkout", "not_a_checkout"),
        (
            Blocker::Operation,
            "operation in progress",
            "operation_in_progress",
        ),
        (Blocker::Unpushed, "unpushed", "unpushed_commits"),
    ];
    for (blocker, reason, code) in cases {
        for via_release in [false, true] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            outlive_grace(&host);
            let hand = upstream_deleted_checkout(&fixture);
            let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
            assert_eq!(plan.externals.len(), 1, "{blocker:?}");
            block(&host, &hand, blocker);
            if via_release {
                let refused =
                    ops::release(&pool, &host, &who("s1", 10), &hand, false).expect_err("kept");
                assert_eq!(refused.code, code, "{blocker:?}");
            } else {
                let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
                    .expect("apply")
                    .kept;
                let reasons: Vec<(&Path, &str)> = kept
                    .iter()
                    .map(|item| (item.path.as_path(), item.reason))
                    .collect();
                assert_eq!(reasons, vec![(hand.as_path(), reason)], "{blocker:?}");
            }
            assert!(
                hand.join("t.txt").exists(),
                "{blocker:?} via release {via_release}"
            );
        }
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
        dx_test_scratch::git(&hand, &hand, &["rev-parse", "--absolute-git-dir"])
            .unwrap()
            .trim(),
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
    let reasons: Vec<&str> = kept.iter().map(|item| item.reason).collect();
    assert_eq!(reasons, vec!["dirty"]);
    assert!(hand.join("wip.txt").exists());
}

#[test]
fn every_external_teardown_keeps_a_worktree_in_use_or_in_doubt() {
    for blocker in [Blocker::Occupied, Blocker::Doubtful, Blocker::Blind] {
        for via_release in [false, true] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            outlive_grace(&host);
            let hand = upstream_deleted_checkout(&fixture);
            let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
            assert_eq!(plan.externals.len(), 1, "{blocker:?}");
            block(&host, &hand, blocker);
            if via_release {
                let refused =
                    ops::release(&pool, &host, &who("s1", 10), &hand, true).expect_err("in use");
                assert_eq!(refused.code, "busy", "{blocker:?}");
            } else {
                let kept = ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock"))
                    .expect("apply")
                    .kept;
                let reasons: Vec<(&Path, &str)> = kept
                    .iter()
                    .map(|item| (item.path.as_path(), item.reason))
                    .collect();
                assert_eq!(reasons, vec![(hand.as_path(), "in use")], "{blocker:?}");
            }
            assert!(
                hand.join("t.txt").exists(),
                "{blocker:?} via release {via_release}"
            );
        }
    }
}
