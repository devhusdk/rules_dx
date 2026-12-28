use crate::host::Host as _;
use crate::host::Server;
use crate::ops::{self, AddRequest, State};
use crate::pool::{Pool, Who, hold_busy_at};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_error::code::ErrorCode;
use dx_path::state;
use dx_process_core::capture;
use dx_test_wait::time_left;
use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process;
use std::sync::mpsc;
use std::thread;

use super::*;

#[test]
fn release_frees_the_slot_and_the_next_add_reuses_it_without_leftovers() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    ignore_dx_local(&fixture);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::create_dir_all(rebuilt_state(&first.path)).expect("state");
    fs::write(rebuilt_state(&first.path).join("scratch.log"), "x").expect("scratch");
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    let released = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    assert_eq!(released.slot, Some(1));
    assert_eq!(
        dx_test_git::git_ok(&first.path, &first.path, &["branch", "--show-current"]),
        ""
    );
    let row = ops::list(&pool, &host, false)
        .expect("list")
        .rows
        .into_iter()
        .find(|row| row.slot == Some(1))
        .expect("row");
    assert_eq!(row.state, State::Free);
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("add b");
    assert_eq!(second.slot, 1);
    assert_eq!(second.path, first.path);
    assert!(!rebuilt_state(&second.path).exists());
    assert_eq!(
        dx_test_git::git_ok(&second.path, &second.path, &["branch", "--show-current"]),
        "feature/b"
    );
}

#[test]
fn release_frees_a_slot_whose_lease_record_is_missing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    drop(dx_test_git::git_ok(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    pool.remove(added.slot);
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("release");
    assert_eq!(released.slot, Some(added.slot));
    assert!(!released.already_free);
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["branch", "--show-current"]),
        ""
    );
    let row = ops::list(&pool, &host, false)
        .expect("list")
        .rows
        .into_iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("row");
    assert_eq!(row.state, State::Free);
}

#[test]
fn release_succeeds_when_the_slot_directory_is_already_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("release");
    assert!(released.already_free);
    assert!(pool.record(added.slot).is_none());
    let _unused36 = ops::release(&pool, &host, &me, &added.path, false).expect("release again");
}

#[test]
fn release_of_a_free_slot_with_its_directory_gone_lets_add_reuse_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused37 = ops::release(&pool, &host, &me, &added.path, false).expect("free the slot");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("release");
    assert!(released.already_free);
    let again = ops::add(&pool, &host, &me, &create("feature/b")).expect("add again");
    assert_eq!(again.slot, added.slot);
    assert!(again.path.exists());
}

#[test]
fn release_of_a_live_holders_slot_whose_directory_is_gone_drops_the_lease() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let released = ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect("release");
    assert!(released.already_free);
    assert!(pool.record(added.slot).is_none());
}

#[test]
fn release_removes_the_empty_slot_that_a_failed_add_leaves_when_the_pool_lock_is_busy() {
    for force in [false, true] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(10);
        let me = who("s1", 10);
        let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let lease = pool.record(added.slot).expect("record");
        let shown = added.path.to_str().expect("path");
        drop(git_in(
            &fixture.main,
            &["worktree", "remove", "--force", "--force", shown],
        ));
        fs::create_dir_all(&added.path).expect("the directory that add made");
        let mut impatient = pool.clone();
        impatient.lock_wait = Duration::ZERO;
        let busy = pool.lock().expect("lock");
        let left = ops::remove_fresh_slot(&impatient, &host, &lease).expect_err("locked");
        assert_eq!(left.code, ErrorCode::PoolBusy);
        drop(busy);

        let adding = pool.try_quiet(added.slot).expect("quiet").expect("free");
        let refused =
            ops::release(&pool, &host, &me, &added.path, force).expect_err("still adding");
        assert_eq!(refused.code, ErrorCode::SlotBusy, "{force}");
        assert!(added.path.exists(), "{force}");
        drop(adding);

        let notes = added.path.join("notes.txt");
        fs::write(&notes, "x").expect("notes");
        let kept = ops::release(&pool, &host, &me, &added.path, false).expect_err("not empty");
        assert_eq!(kept.code, ErrorCode::NotACheckout, "{force}");
        fs::remove_file(&notes).expect("notes");

        let released = ops::release(&pool, &host, &me, &added.path, force).expect("release");
        assert!(released.already_free, "{force}");
        assert!(!added.path.exists(), "{force}");
        assert!(pool.record(added.slot).is_none(), "{force}");
        let again = ops::add(&pool, &host, &me, &create("feature/b")).expect("add again");
        assert_eq!(again.slot, added.slot, "{force}");
    }
}

#[test]
fn release_judges_the_lease_that_a_failed_add_left_behind() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let earlier = pool.record(added.slot).expect("record");
    let mut adding = earlier.clone();
    adding.session = Some("s2".to_owned());
    adding.branch = Some("feature/b".to_owned());
    let other = who("s3", 30);
    let release = || ops::release_held(&pool, &host, &other, &adding, None, false);

    let refused = release().expect_err("leased to its earlier holder again");
    assert_eq!(refused.code, ErrorCode::SlotLeased);
    assert!(
        refused.message.contains("leased to session s1 pid 10;"),
        "{}",
        refused.message
    );

    let mut freed = earlier;
    freed.free();
    pool.write(&freed).expect("free");
    let released = release().expect("free already");
    assert!(released.already_free);
    assert_eq!(released.slot, Some(added.slot));
}

#[test]
fn release_of_a_record_less_slot_keeps_the_holder_check() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let other = who("s2", 20);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    pool.remove(added.slot);
    fs::write(added.path.join("b.txt"), "new\n").expect("write");
    dx_test_git::commit_all(&added.path, &added.path, "local");
    let err = ops::release(&pool, &host, &other, &added.path, false).expect_err("refused");
    assert_eq!(err.code, ErrorCode::SlotLeased);
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["branch", "--show-current"]),
        "feature/a"
    );
    let _unused42 = ops::release(&pool, &host, &other, &added.path, true).expect("forced");
}

#[test]
fn release_refuses_uncommitted_changes_unless_forced() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(added.path.join("a.txt"), "changed\n").expect("edit");
    let refused = ops::release(&pool, &host, &me, &added.path, false).expect_err("dirty");
    assert_eq!(refused.code, ErrorCode::DirtySlot);
    assert!(!refused.usage);
    let forced = ops::release(&pool, &host, &me, &added.path, true).expect("forced");
    assert!(!forced.already_free);
}

#[test]
fn a_forced_release_frees_a_slot_stopped_on_a_conflict() {
    for operation in ["rebase", "merge", "cherry-pick"] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let git = |args: &[&str]| dx_test_git::git_ok(&added.path, &added.path, args);
        drop(git(&["switch", "--quiet", "-c", "other"]));
        fs::write(added.path.join("a.txt"), "theirs\n").expect("theirs");
        drop(git(&["commit", "--quiet", "-am", "theirs"]));
        drop(git(&["switch", "--quiet", "feature/a"]));
        fs::write(added.path.join("a.txt"), "ours\n").expect("ours");
        drop(git(&["commit", "--quiet", "-am", "ours"]));
        let stopped = dx_test_git::git(&added.path, &added.path, &[operation, "other"]);
        assert!(stopped.is_err(), "{operation} conflicts");

        let forced = ops::release(&pool, &host, &me, &added.path, true).expect(operation);

        assert!(!forced.already_free, "{operation}");
        assert!(
            !pool.record(added.slot).expect("record").held,
            "{operation}"
        );
        let conflicted = fs::read_to_string(added.path.join("a.txt")).expect("kept");
        assert!(conflicted.contains("<<<<<<<"), "{operation}: {conflicted}");
    }
}

#[test]
fn only_prune_deletes_the_work_that_a_forced_release_gave_up() {
    for (blocker, reason) in [
        (Blocker::Dirty, "dirty"),
        (Blocker::Ignored, "ignored files"),
        (Blocker::Unpushed, "unpushed"),
    ] {
        for held in [true, false] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            let me = who("s1", 10);
            let old = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
            if !held {
                let _unused = ops::release(&pool, &host, &me, &old.path, false).expect("release");
            }
            block(&host, &old.path, blocker);
            let listed = |on: &FakeHost| {
                ops::prune_plan(&pool, on, ops::Trigger::LowDisk)
                    .expect("plan")
                    .slots
                    .into_iter()
                    .find(|slot| slot.slot == old.slot)
                    .map(|slot| slot.reason)
            };
            let row_reason = || {
                let mut rows = ops::list(&pool, &host, false)
                    .expect("list")
                    .rows
                    .into_iter();
                rows.find(|row| row.slot == Some(old.slot))?.reason
            };
            assert_eq!(listed(&host), None);

            let forced = ops::release(&pool, &host, &me, &old.path, true).expect("forced");
            assert_eq!(forced.already_free, !held);
            assert_eq!(forced.warnings.len(), 1, "{:?}", forced.warnings);
            assert_eq!(listed(&host), Some(Some(reason)));
            assert_eq!(row_reason(), Some(reason));

            host.advance(31 * 24 * 60 * 60);
            let other = ops::add(&pool, &host, &me, &create("feature/b")).expect("another slot");
            assert_ne!(other.path, old.path);
            assert!(old.path.exists(), "add never deletes work");

            host.occupy(&old.path);
            let busy = ops::prune(&pool, &host, true, false, None).expect("prune");
            assert_eq!(busy.skipped_slots.len(), 1);
            assert!(old.path.exists());

            host.vacate();
            let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
            assert!(!old.path.exists());
            assert!(pool.record(old.slot).is_none());
        }
    }
}

const LATER_WORK: [(&str, Work); 4] = [
    ("a new commit", |slot| commit_in(slot, "later.txt")),
    ("a newly changed file", |slot| {
        fs::write(slot.join("a.txt"), "changed later\n").expect("edit");
    }),
    ("another edit of a file that was changed before", |slot| {
        fs::write(slot.join("wip.txt"), "more than before\n").expect("edit");
    }),
    ("a change that is only staged", |slot| {
        drop(git_in(slot, &["add", "wip.txt"]));
        drop(git_in(slot, &["update-index", "--force-remove", "a.txt"]));
    }),
];

#[test]
fn prune_keeps_work_that_is_newer_than_the_forced_release() {
    for (name, work) in LATER_WORK {
        for held in [true, false] {
            for before_the_plan in [true, false] {
                let fixture = Fixture::new();
                let pool = fixture.pool();
                let host = FakeHost::new();
                let me = who("s1", 10);
                let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
                if !held {
                    let _free =
                        ops::release(&pool, &host, &me, &slot.path, false).expect("release");
                }
                block(&host, &slot.path, Blocker::Dirty);
                let _forced = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
                let plan = || ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
                let planned = plan();
                assert_eq!(planned.slots.len(), 1, "{name}");

                work(&slot.path);
                if before_the_plan {
                    assert!(plan().slots.is_empty(), "{name}");
                    let listing = ops::list(&pool, &host, false).expect("list");
                    assert!(!slot_one(&listing).prunable, "{name}");
                    assert!(slot_one(&listing).reason.is_some(), "{name}");
                    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
                } else {
                    let lock = pool.lock().expect("lock");
                    let applied = ops::prune_apply(&pool, &host, &planned, &lock).expect("apply");
                    assert_eq!(applied.skipped_slots.len(), 1, "{name}");
                }
                assert!(slot.path.join("wip.txt").exists(), "{name}");
                assert!(pool.record(slot.slot).is_some(), "{name}");

                let _again = ops::release(&pool, &host, &me, &slot.path, true).expect("again");
                let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
                assert!(!slot.path.exists(), "{name}");
            }
        }
    }
}

#[test]
fn a_cache_that_dx_deletes_by_itself_is_no_work_newer_than_the_forced_release() {
    let fixture = Fixture::new();
    ignore_dx_local(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let cache = tagged_cache(&slot.path, "launcher");
    block(&host, &slot.path, Blocker::Dirty);
    let _forced = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
    fs::remove_dir_all(&cache).expect("cache");
    fs::create_dir_all(rebuilt_state(&slot.path)).expect("state");
    fs::write(rebuilt_state(&slot.path).join("made"), "x").expect("state");
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(!slot.path.exists());
}

fn dirty_slot_with_an_output_base_inside(
    pool: &Pool,
    host: &FakeHost,
    me: &Who,
    held: bool,
) -> (ops::Added, PathBuf) {
    let slot = ops::add(pool, host, me, &create("feature/a")).expect("add");
    if !held {
        let _free = ops::release(pool, host, me, &slot.path, false).expect("release");
        host.advance(2 * 24 * 60 * 60);
    }
    let root = slot.path.join("out");
    let base = root.join("base");
    output_base_at(&base, &slot.path);
    host.roots.lock().expect("roots").push(root);
    host.serve(42, &slot.path);
    block(host, &slot.path, Blocker::Dirty);
    (slot, base)
}

#[test]
fn prune_deletes_given_up_work_after_the_release_emptied_an_output_base_in_the_slot() {
    for held in [true, false] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let (slot, base) = dirty_slot_with_an_output_base_inside(&pool, &host, &me, held);
        let forced = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
        assert!(emptied(&base), "{held}");
        assert!(
            forced.warnings[0].message.contains("will delete it"),
            "{held}: {:?}",
            forced.warnings
        );
        let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
        assert!(!slot.path.exists(), "{held}");
    }
}

#[test]
fn prune_keeps_work_that_changed_while_the_release_emptied_an_output_base_in_the_slot() {
    for held in [true, false] {
        for while_the_server_stops in [true, false] {
            let case = (held, while_the_server_stops);
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            let me = who("s1", 10);
            let (slot, base) = dirty_slot_with_an_output_base_inside(&pool, &host, &me, held);
            let work = slot.path.join("wip.txt");
            let edited = work.clone();
            let hook = if while_the_server_stops {
                &host.on_shutdown
            } else {
                &host.on_remove
            };
            *hook.lock().expect("hook") = Some(Box::new(move || {
                fs::write(edited, "more than before\n").expect("edit");
            }));

            let forced = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
            assert!(emptied(&base), "{case:?}");
            assert_eq!(
                fs::read_to_string(&work).expect("work"),
                "more than before\n",
                "{case:?}"
            );
            assert!(
                forced.warnings[0].message.contains("keeps it"),
                "{case:?}: {:?}",
                forced.warnings
            );
            let _kept = ops::prune(&pool, &host, true, false, None).expect("prune");
            assert!(work.exists(), "{case:?}");

            let _again = ops::release(&pool, &host, &me, &slot.path, true).expect("again");
            let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
            assert!(!slot.path.exists(), "{case:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn prune_keeps_work_that_the_forced_release_could_not_read() {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;

    dx_test_scratch::obey_permissions();
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    block(&host, &slot.path, Blocker::Dirty);
    let denied = slot.path.join("denied");
    fs::create_dir_all(&denied).expect("dir");
    fs::write(denied.join("notes.txt"), "x").expect("notes");
    fs::set_permissions(&denied, Permissions::from_mode(0o000)).expect("deny");
    let forced = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
    fs::set_permissions(&denied, Permissions::from_mode(0o755)).expect("allow");
    assert_eq!(forced.warnings.len(), 1, "{:?}", forced.warnings);
    assert!(
        forced.warnings[0].message.contains("keeps it"),
        "{:?}",
        forced.warnings
    );
    let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(denied.join("notes.txt").exists());
}

#[test]
fn release_refuses_commits_that_are_on_no_remote_unless_forced() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(added.path.join("b.txt"), "new\n").expect("write");
    dx_test_git::commit_all(&added.path, &added.path, "local");
    let refused = ops::release(&pool, &host, &me, &added.path, false).expect_err("unpushed");
    assert_eq!(refused.code, ErrorCode::UnpushedCommits);
    drop(dx_test_git::git_ok(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    let _unused46 =
        ops::release(&pool, &host, &me, &added.path, false).expect("pushed work releases");
}

#[test]
fn release_of_a_slot_leased_to_another_live_session_is_a_usage_error() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let refused =
        ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect_err("not yours");
    assert!(refused.usage);
    assert_eq!(refused.code, ErrorCode::SlotLeased);
    assert_eq!(
        refused.message,
        "slot 1 is leased to session s1 pid 10; only that holder can release it unless it is reclaimable, or pass --force"
    );
    let _unused47 =
        ops::release(&pool, &host, &who("s2", 20), &added.path, true).expect("force overrides");
}

#[test]
fn a_stale_lease_does_not_release_the_slot_leased_again_after_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("worktree-a")).expect("a");
    let snapshot = pool.record(first.slot).expect("record");
    host.advance(120);
    let _unused48 = ops::release(&pool, &host, &me, &first.path, false).expect("release a");
    let again = ops::add(&pool, &host, &me, &create("worktree-c")).expect("c");
    assert_eq!(again.slot, first.slot);
    let shutdowns = host.shutdown_count();
    let refused = ops::release_lease(&pool, &host, &me, &snapshot).expect_err("stale");
    assert_eq!(refused.code, ErrorCode::LeaseChanged);
    assert!(!refused.usage);
    assert_eq!(
        refused.message,
        "slot 1 was leased again; run dx worktree list to see its holder"
    );
    let record = pool.record(first.slot).expect("record");
    assert!(record.held);
    assert_eq!(record.branch.as_deref(), Some("worktree-c"));
    assert_eq!(
        dx_test_git::git_ok(&again.path, &again.path, &["branch", "--show-current"]),
        "worktree-c"
    );
    assert_eq!(host.shutdown_count(), shutdowns);
}

#[test]
fn another_live_agent_in_the_same_session_cannot_release_or_reuse_the_slot_without_force() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = agent("s1", "a1", 10);
    let second = agent("s1", "a2", 10);
    let added = ops::add(&pool, &host, &first, &create("feature/a")).expect("add");
    drop(dx_test_git::git_ok(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    let mine = ops::add(&pool, &host, &first, &existing("feature/a")).expect("mine");
    assert!(mine.reused);
    let refused = ops::release(&pool, &host, &second, &added.path, false).expect_err("not yours");
    assert_eq!(refused.code, ErrorCode::SlotLeased);
    assert_eq!(
        refused.message,
        "slot 1 is leased to session s1 agent a1 pid 10; only that holder can release it unless it is reclaimable, or pass --force"
    );
    let taken = ops::add(&pool, &host, &second, &existing("feature/a")).expect_err("not yours");
    assert_eq!(taken.code, ErrorCode::BranchHeld);
    assert_eq!(
        taken.message,
        format!(
            "branch feature/a is held by slot 1 at {}, leased to session s1 agent a1 pid 10; pick another branch or pass --force to take it over",
            added.path.display()
        )
    );
    let main_thread = who("s1", 10);
    assert_eq!(
        ops::release(&pool, &host, &main_thread, &added.path, false)
            .expect_err("not the main thread's")
            .code,
        ErrorCode::SlotLeased
    );
    let other = ops::add(&pool, &host, &second, &create("feature/b")).expect("own slot");
    assert_ne!(other.slot, added.slot);
    let holders: Vec<Option<String>> = ops::list(&pool, &host, false)
        .expect("list")
        .rows
        .into_iter()
        .map(|row| row.holder)
        .collect();
    assert_eq!(
        holders,
        [
            Some("session s1 agent a1 pid 10".to_owned()),
            Some("session s1 agent a2 pid 10".to_owned())
        ]
    );
    let adopted = ops::add(&pool, &host, &second, &forced("feature/a")).expect("forced");
    assert!(adopted.reused);
    assert_eq!(adopted.slot, added.slot);
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["branch", "--show-current"]),
        "feature/a"
    );
    assert!(pool.record(added.slot).expect("record").held_by(&second));
    let _unused50 = ops::release(&pool, &host, &first, &added.path, true).expect("force releases");
}

#[test]
fn release_refuses_user_data_that_git_does_not_ignore() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    commit_in(&added.path, ".dx/bazelrc");
    dx_testing::write(&added.path.join(".cache/dx/notes/todo.txt"), "x\n");
    let refused = ops::release(&pool, &host, &me, &added.path, false).expect_err("kept");
    assert_eq!(refused.code, ErrorCode::DirtySlot);
}

#[test]
fn release_treats_an_interrupted_dx_state_write_as_its_own() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    ignore_dx_local(&fixture);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    drop(dx_test_git::git_ok(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    let local = state::local_dir(&added.path);
    fs::create_dir_all(&local).expect("local");
    let staged = local.join(format!(".{}.p6WcEf.tmp", state::SYNC_TARGETS));
    fs::write(staged, "x").expect("staged");
    let user = local.join(format!(".{}.p6WcEf.tmp", state::TIMINGS));
    fs::write(&user, "x").expect("user");
    let refused = ops::release(&pool, &host, &me, &added.path, false).expect_err("kept");
    assert_eq!(refused.code, ErrorCode::IgnoredFiles);
    fs::remove_file(&user).expect("remove user");
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("released");
    assert_eq!(released.slot, Some(added.slot));
}

#[test]
fn a_process_in_a_slot_with_a_gone_holder_blocks_a_release_by_another_session() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    host.occupy(&first.path);
    let other = who("s2", 20);
    let refused = ops::release(&pool, &host, &other, &first.path, false).expect_err("pinned");
    assert_eq!(refused.code, ErrorCode::SlotLeased);
    host.vacate();
    let _unused75 = ops::release(&pool, &host, &other, &first.path, false).expect("released");
}

#[test]
fn release_stops_no_server_when_none_runs_in_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused98 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert_eq!(host.shutdown_paths(), Vec::<PathBuf>::new());
}

#[test]
fn release_stops_the_server_of_its_slot_only() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    host.serve(80, &left_value.path);
    host.serve(81, &right_value.path);
    let _unused99 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert_eq!(host.shutdown_paths(), vec![left_value.path]);
    let left: Vec<u32> = host.servers().iter().map(|server| server.pid).collect();
    assert_eq!(left, vec![81]);
}

#[test]
fn release_of_a_slot_waits_for_the_pool_lock() {
    let fixture = Fixture::new();
    let mut pool = fixture.pool();
    pool.lock_wait = Duration::ZERO;
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _held = pool.lock().expect("lock");
    let refused = ops::release(&pool, &host, &me, &added.path, true).expect_err("busy");
    assert_eq!(refused.code, ErrorCode::PoolBusy);
    assert_eq!(
        refused.message,
        "another dx worktree command holds the pool lock; run the command again"
    );
    let record = pool.record(added.slot).expect("record");
    assert!(record.held);
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["branch", "--show-current"]),
        "feature/a"
    );
}

#[test]
fn release_rejects_paths_that_are_not_worktrees() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let refused =
        ops::release(&pool, &host, &who("s1", 10), &fixture.main, true).expect_err("main checkout");
    assert_eq!(refused.code, ErrorCode::NotASlot);
    assert_eq!(
        refused.message,
        format!(
            "{} is not a dx worktree slot or a worktree of this repository; pass a path from dx worktree list",
            fixture.main.display()
        )
    );
    assert!(fixture.main.exists());
}

#[test]
fn refusals_name_the_next_step() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let invalid = ops::add(&pool, &host, &me, &existing("x y")).expect_err("invalid");
    assert_eq!(invalid.code, ErrorCode::InvalidBranch);
    assert_eq!(
        invalid.message,
        "\"x y\" is not a branch name; pick a name that git check-ref-format --branch accepts"
    );
    let unknown_request = AddRequest {
        create: Some("nope".to_owned()),
        ..existing("feature/n")
    };
    let unknown = ops::add(&pool, &host, &me, &unknown_request).expect_err("unknown");
    assert_eq!(unknown.code, ErrorCode::UnknownRef);
    assert_eq!(
        unknown.message,
        "--create base nope does not name a commit; pass --create=origin/<branch> or a commit"
    );
    let empty = pool.slot_path(9);
    fs::create_dir_all(&empty).expect("slot dir");
    let missing = ops::release(&pool, &host, &me, &empty, false).expect_err("no lease");
    assert_eq!(missing.code, ErrorCode::NotASlot);
    assert_eq!(
        missing.message,
        "slot 9 has no lease record; pass a path from dx worktree list"
    );
    let unheld = ops::path_of(&pool, "feature/none").expect_err("unheld");
    assert_eq!(unheld.code, ErrorCode::BranchNotHeld);
    assert_eq!(
        unheld.message,
        "no checkout holds branch feature/none; run dx worktree add feature/none"
    );
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["remote", "remove", "origin"],
    ));
    let no_default = ops::add(&pool, &host, &me, &existing("feature/fresh")).expect_err("no base");
    assert_eq!(no_default.code, ErrorCode::NoDefaultBranch);
    assert_eq!(
        no_default.message,
        "cannot find the default branch: origin/HEAD, origin/main and origin/master are all missing; pass --create=<ref>"
    );
}

#[test]
fn a_hostile_global_git_config_does_not_break_add_or_release() {
    let fixture = Fixture::new();
    let hooks = fixture.cache.parent().expect("root").join("hooks");
    fs::create_dir_all(&hooks).expect("hooks");
    let config = hooks.join("gitconfig");
    fs::write(
        &config,
        format!(
            "[core]\n\thooksPath = {}\n[commit]\n\tgpgsign = true\n",
            hooks.display()
        ),
    )
    .expect("config");
    let mut command = capture::git(&fixture.main);
    let _unused247 = command.args(["config", "--get", "commit.gpgsign"]);
    let _unused248 = command.env("GIT_CONFIG_GLOBAL", &config);
    let _unused249 = dx_test_git::isolate_git(&mut command, &fixture.main);
    let output = capture::run_captured(&mut command, capture::DEFAULT_TIMEOUT).expect("git");
    assert!(output.stdout.is_empty(), "isolation overrides the config");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/h")).expect("add");
    let _unused250 = ops::release(&pool, &host, &me, &added.path, false).expect("release");
}

#[test]
fn release_removes_the_output_base_of_its_slot_and_keeps_other_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let base_a = output_base(&roots, "aaa", &first.path);
    let base_b = output_base(&roots, "bbb", &second.path);
    let _released = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    assert!(emptied(&base_a), "the released slot's output base goes");
    assert!(!emptied(&base_b), "a held slot's output base stays");
}

#[test]
fn release_keeps_the_output_base_whose_server_will_not_stop() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let base = output_base(&roots, "aaa", &slot.path);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path.clone()),
        output_base: Some(base.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    host.stubborn(42);
    let _released = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    assert!(!emptied(&base), "a running server owns the base");
}

#[test]
fn release_stops_the_server_and_removes_the_output_base_of_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    host.live(10);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let base = output_base(&roots, "aaa", &slot.path);
    host.servers.lock().expect("servers").push(Server {
        pid: 42,
        rss_bytes: 0,
        workspace: Some(slot.path.clone()),
        output_base: Some(base.clone()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let _released = ops::release(&pool, &host, &me, &slot.path, false).expect("release");
    assert_eq!(host.shutdown_paths(), [slot.path]);
    assert!(host.servers().is_empty(), "the slot's server is stopped");
    assert!(emptied(&base), "the slot's output base is removed");
}

#[test]
fn a_dx_command_in_a_released_slot_refuses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let slot = pool.slot_of(&path).expect("slot");
    let seen = pool.record(slot).expect("record");
    let base = path.parent().expect("pool base").to_path_buf();
    let released = format!(
        "slot {slot} at {} was released; run dx worktree add <branch> to lease a slot",
        base.join(slot.to_string()).display()
    );
    let mut freed = seen.clone();
    freed.free();
    pool.write(&freed).expect("free");
    let waited =
        hold_busy_at(&base, &seen, time_left(), command_clock).expect_err("released meanwhile");
    assert_eq!(waited.message(), released);
    pool.write(&seen).expect("lease again");
    let _unused = ops::release(&pool, &host, &who("s1", 10), &path, true).expect("release");
    host.advance(ops::RELEASE_LIVE_IDLE_SECS + 1);
    let free = pool.record(slot).expect("record");
    let stale =
        hold_busy_at(&base, &free, time_left(), command_clock).expect_err("a released slot");
    assert_eq!(stale.message(), released);
}

#[test]
fn a_release_counts_only_the_output_bases_it_deletes() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (_, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    host.advance(ops::RELEASE_IDLE_SECS);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.releases.len(), 1);
    assert_eq!(plan.releases[0].bytes, 4096);
    assert_eq!(host.disk_paths(), vec![base]);
}

#[cfg(target_os = "linux")]
#[test]
fn add_reuses_the_released_slot_its_callers_shell_sits_in_and_never_grows_past_the_limit() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    host.max_slots.store(2, Ordering::SeqCst);
    let shell = shell_in::ShellIn::start(&first.path);
    *host.scan_as.lock().expect("scan as") = Some(shell.caller);
    let mut neighbour = dx_test_scratch::KillOnDrop::new(
        process::Command::new(dx_testing::process_probe())
            .arg("--hold")
            .current_dir(&first.path)
            .spawn()
            .expect("neighbour"),
    );
    let full = ops::add(&pool, &host, &me, &create("feature/c")).expect_err("full");
    neighbour.stop().expect("stop");
    assert_eq!(full.code, ErrorCode::PoolFull);
    assert_eq!(pool.records().len(), 2);
    assert!(!pool.slot_path(3).exists());
    let again = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(again.slot, first.slot);
    assert_eq!(pool.records().len(), 2);
}

#[test]
fn a_dx_command_waiting_on_the_slot_gate_refuses_once_the_slot_is_released() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let slot = pool.slot_of(&path).expect("slot");
    let seen = pool.record(slot).expect("record");
    let base = path.parent().expect("pool base").to_path_buf();
    let released = format!(
        "slot {slot} at {} was released; run dx worktree add <branch> to lease a slot",
        base.join(slot.to_string()).display()
    );
    let gate = pool.busy_path(slot);
    let quiet = pool.try_quiet(slot).expect("quiet").expect("free");
    let let_go = Arc::new(AtomicBool::new(false));
    let seen_let_go = Arc::clone(&let_go);
    let (ready_tx, ready) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let locked = lease::acquire_shared_at(&gate, Duration::ZERO).is_err();
        ready_tx.send(locked).expect("ready");
        let outcome = hold_busy_at(&base, &seen, time_left(), command_clock)
            .err()
            .map(|error| error.message().to_owned());
        (outcome, seen_let_go.load(Ordering::SeqCst))
    });
    assert!(
        ready.recv().expect("ready"),
        "the command found the gate held"
    );
    let mut freed = pool.record(slot).expect("record");
    freed.free();
    pool.write(&freed).expect("free");
    let_go.store(true, Ordering::SeqCst);
    drop(quiet);
    let (outcome, finished_after_let_go) = waiter.join().expect("waiter");
    assert!(
        finished_after_let_go,
        "the command finished before the gate was let go"
    );
    assert_eq!(outcome, Some(released));
}

fn leased_to_a_gone_holder(host: &FakeHost, pool: &Pool) -> PathBuf {
    host.live(10);
    let added = ops::add(pool, host, &who("s1", 10), &create("feature/a")).expect("add");
    host.kill(10);
    host.advance(ops::STOP_GRACE_SECS);
    added.path
}

#[test]
fn release_waits_for_a_process_that_is_still_leaving_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let path = leased_to_a_gone_holder(&host, &pool);
    host.occupy(&path);
    host.scan_script
        .lock()
        .expect("script")
        .extend([vec![path.clone()], Vec::new()]);
    let released = ops::release(&pool, &host, &who("s2", 20), &path, false).expect("release");
    assert!(!released.already_free);
    assert_eq!(host.pauses.load(Ordering::SeqCst), 1);
}

#[test]
fn release_names_the_process_that_stays_in_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    *host.linger.lock().expect("linger") = Some(Duration::ZERO);
    let path = leased_to_a_gone_holder(&host, &pool);
    host.occupy(&path);
    let refused = ops::release(&pool, &host, &who("s2", 20), &path, false).expect_err("occupied");
    assert_eq!(refused.code, ErrorCode::SlotLeased);
    assert_eq!(
        refused.message,
        "slot 1 is leased to session s1 pid 10 (gone); only that holder can release it unless it is reclaimable, or pass --force (a process is still running inside the slot)"
    );
}
