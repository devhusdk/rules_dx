use crate::git;
use crate::hook;
use crate::keep::keep;
use crate::ops::{self, AddRequest};
use crate::pool::Who;
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_os_sys_core::fs::link_dir;
use dx_path::state;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

use super::*;

#[test]
fn add_warns_when_origin_cannot_be_fetched() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let missing = fixture.main.parent().expect("root").join("missing.git");
    fixture.set_origin(&missing);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.warnings.len(), 1, "{:?}", added.warnings);
    assert_eq!(
        added.warnings[0].code,
        NoticeCode::Error(ErrorCode::FetchFailed)
    );
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["branch", "--show-current"]),
        "feature/a"
    );
}

#[test]
fn add_has_no_warnings_when_origin_fetches() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert!(added.warnings.is_empty(), "{:?}", added.warnings);
}

#[test]
fn another_session_cannot_renew() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.kill(10);
    host.advance(ops::STOP_GRACE_SECS);
    host.live(20);
    let other = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a"));
    let renewed = other.iter().any(|added| {
        added
            .warnings
            .iter()
            .any(|w| w.code == NoticeCode::HolderRenewed)
    });
    assert!(!renewed, "{other:?}");
    let record = pool
        .records()
        .into_iter()
        .find(|reader| reader.slot == first.slot)
        .expect("record");
    assert_ne!(record.session.as_deref(), Some("s1"));
}

#[test]
fn re_adding_a_held_branch_does_not_fetch_origin() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let missing = fixture.main.parent().expect("root").join("missing.git");
    fixture.set_origin(&missing);
    let again = ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("re-add");
    assert!(again.reused);
    assert_eq!(again.path, first.path);
    assert!(again.base.is_none());
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    let other = ops::add(&pool, &host, &who("s1", 10), &create("feature/b")).expect("add b");
    assert_eq!(other.warnings.len(), 1, "{:?}", other.warnings);
    assert_eq!(
        other.warnings[0].code,
        NoticeCode::Error(ErrorCode::FetchFailed)
    );
}

#[test]
fn a_failed_switch_still_deletes_the_stale_slots_it_took_the_records_of() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused53 = ops::release(&pool, &host, &me, &first.path, true).expect("release a");
    host.advance(31 * DAY);
    let _unused54 = ops::release(&pool, &host, &me, &second.path, true).expect("release b");
    let heads = fixture.main.join(".git/refs/heads/feature");
    fs::create_dir_all(&heads).expect("heads");
    fs::write(heads.join("c.lock"), "").expect("lock the new branch");
    let broken = ops::add(&pool, &host, &me, &create("feature/c"));
    let error = broken.expect_err("switch fails");
    assert_eq!(error.code, ErrorCode::GitFailed);
    assert!(!error.usage);
    assert!(!first.path.exists(), "the stale checkout is deleted");
    assert!(pool.record(first.slot).is_none());
    let freed = pool.record(second.slot).expect("slot 2 record kept");
    assert!(!freed.held, "slot 2 is marked free again");
    let entry = listed(&fixture.main, &second.path).expect("slot 2 listed");
    assert!(entry.locked, "{entry:?}");
}

#[test]
fn add_deletes_the_oldest_pushed_free_slot_above_the_limit() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let slots = three_free_slots(&pool, &host, &me);
    let listing = ops::list(&pool, &host, true).expect("list");
    let flagged: Vec<Option<u32>> = listing
        .rows
        .iter()
        .filter(|row| row.prunable)
        .map(|row| row.slot)
        .collect();
    assert_eq!(flagged, vec![Some(slots[0].slot)]);
    let (kept, gone) = gone_after_add(&pool, &host, &me, &slots);
    let oldest_other = slots.iter().find(|old| old.slot != kept).expect("other");
    assert_eq!(gone, vec![oldest_other.slot]);
    assert_eq!(pool.records().len(), 2);
}

#[test]
fn add_keeps_a_free_slot_with_an_ignored_file() {
    assert_refused(|_, slot| {
        let common = dx_test_git::git_ok(
            &slot.path,
            &slot.path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        );
        let exclude = Path::new(common.trim()).join("info");
        fs::create_dir_all(&exclude).expect("info");
        fs::write(exclude.join("exclude"), "ignored.txt\n").expect("exclude");
        fs::write(slot.path.join("ignored.txt"), "x\n").expect("write");
    });
}

#[test]
fn add_keeps_a_free_slot_with_an_untracked_file() {
    assert_refused(|_, slot| {
        fs::write(slot.path.join("n.txt"), "x\n").expect("write");
    });
}

#[test]
fn add_keeps_a_free_slot_in_the_middle_of_a_rebase() {
    assert_refused(|_, slot| {
        let dir = dx_test_git::git_ok(&slot.path, &slot.path, &["rev-parse", "--absolute-git-dir"]);
        fs::create_dir_all(Path::new(dir.trim()).join("rebase-merge")).expect("state");
    });
}

#[test]
fn add_never_deletes_a_slot_that_is_still_held() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let held = ops::add(&pool, &host, &me, &create("feature/h")).expect("h");
    let spare = ops::add(&pool, &host, &me, &create("feature/s")).expect("s");
    let _unused = ops::release(&pool, &host, &me, &spare.path, true).expect("release");
    host.max_slots.store(1, Ordering::SeqCst);
    host.advance(10);
    let other = who("s2", 10);
    let _unused58 = ops::add(&pool, &host, &other, &create("feature/d")).expect("d");
    assert!(held.path.exists());
    assert!(pool.record(held.slot).is_some());
}

#[test]
fn add_keeps_free_slots_with_commits_on_no_branch_above_the_limit() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    fs::write(left_value.path.join("n.txt"), "n\n").expect("write");
    drop(dx_test_git::git_ok(
        &left_value.path,
        &left_value.path,
        &["add", "n.txt"],
    ));
    drop(dx_test_git::git_ok(
        &left_value.path,
        &left_value.path,
        &["commit", "--quiet", "-m", "local"],
    ));
    host.advance(10);
    let _unused61 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let _unused62 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["branch", "-D", "feature/a"],
    ));
    assert!(
        pool.record(left_value.slot)
            .is_some_and(|reader| !reader.held)
    );
    host.max_slots.store(1, Ordering::SeqCst);
    let listing = ops::list(&pool, &host, true).expect("list");
    assert!(
        listing
            .rows
            .iter()
            .all(|row| row.slot != Some(left_value.slot) || !row.prunable)
    );
    let _unused63 = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert!(
        left_value.path.exists(),
        "the free slot with unpushed work stays"
    );
    assert!(pool.record(left_value.slot).is_some());
}

#[test]
fn add_at_the_limit_reuses_a_free_slot_whose_commits_stay_on_a_branch() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let merged = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _held = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    commit_in(&merged.path, "n.txt");
    let _unused = ops::release(&pool, &host, &me, &merged.path, true).expect("release a");
    host.max_slots.store(2, Ordering::SeqCst);
    let reused = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(reused.slot, merged.slot);
    assert_eq!(pool.records().len(), 2);
    let kept = dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["rev-list", "--count", "origin/main..feature/a"],
    );
    assert_eq!(kept.trim(), "1");
}

#[test]
fn deleting_free_slots_drops_dx_drift_and_keeps_branch_commits() {
    for via_add in [false, true] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(10);
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
        let drifted = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
        commit_in(&drifted.path, ".dx/bazelrc");
        fs::write(drifted.path.join(".dx/bazelrc"), "rendered again\n").expect("drift");
        fs::write(drifted.path.join(".dx/new"), "\n").expect("new render");
        for added in [&first, &drifted] {
            let _released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        }
        host.advance(31 * DAY);
        if via_add {
            let again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("a");
            assert_eq!(again.path, first.path);
        } else {
            let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
            assert!(
                pruned.skipped_slots.is_empty(),
                "{:?}",
                pruned.skipped_slots
            );
        }
        assert!(!drifted.path.exists(), "via add {via_add}");
        assert!(pool.record(drifted.slot).is_none(), "via add {via_add}");
        let kept = dx_test_git::git_ok(
            &fixture.main,
            &fixture.main,
            &["rev-list", "--count", "origin/main..feature/b"],
        );
        assert_eq!(kept.trim(), "1", "via add {via_add}");
    }
}

#[test]
fn pool_full_counts_held_slots_apart_from_free_slots_that_keep_work() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let dirty = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _held = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    fs::write(dirty.path.join("n.txt"), "n\n").expect("write");
    let _unused = ops::release(&pool, &host, &me, &dirty.path, true).expect("release a");
    host.max_slots.store(2, Ordering::SeqCst);
    let full = ops::add(&pool, &host, &me, &create("feature/c")).expect_err("full");
    assert_eq!(full.code, ErrorCode::PoolFull);
    assert!(
        full.message.contains("2 slots exist, 1 of them held"),
        "{}",
        full.message
    );
    assert!(dirty.path.join("n.txt").exists());
}

#[test]
fn add_recovers_a_deleted_slot_that_git_still_holds_locked() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let gone = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused = ops::release(&pool, &host, &me, &gone.path, false).expect("release a");
    fs::remove_dir_all(&gone.path).expect("delete slot");
    let added = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(added.slot, gone.slot);
    assert!(added.path.join(".git").exists());
}

#[test]
fn add_leaves_a_free_slot_it_could_not_reuse_to_the_next_add() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let edited = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let note = edited.path.join("n.txt");
    fs::write(&note, "n\n").expect("write");
    let _released = ops::release(&pool, &host, &me, &edited.path, true).expect("release");
    host.max_slots.store(1, Ordering::SeqCst);
    host.live(11);
    let bypass = Who {
        bypass: true,
        ..who("s2", 11)
    };
    *host.on_alive_check.lock().expect("hook") = Some((
        11,
        Box::new(move |_| fs::remove_file(note).expect("remove the note")),
    ));
    let added = ops::add(&pool, &host, &bypass, &create("feature/b")).expect("b");
    assert!(
        host.on_alive_check.lock().expect("hook").is_none(),
        "the note went away during the add"
    );
    assert_ne!(added.slot, edited.slot);
    assert!(edited.path.exists());
    let next = ops::add(&pool, &host, &bypass, &create("feature/c")).expect("c");
    assert_eq!(next.slot, edited.slot);
}

#[test]
fn the_surplus_is_the_longest_unused_slots_without_work() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let added = ["feature/a", "feature/b", "feature/c", "feature/d"]
        .map(|branch| ops::add(&pool, &host, &me, &create(branch)).expect("add"));
    let [edited, second, third, _newest] = &added;
    for slot in &added {
        host.advance(10);
        let _released = ops::release(&pool, &host, &me, &slot.path, true).expect("release");
    }
    fs::write(edited.path.join("n.txt"), "n\n").expect("write");
    host.max_slots.store(2, Ordering::SeqCst);
    let listing = ops::list(&pool, &host, true).expect("list");
    let surplus: Vec<Option<u32>> = listing
        .rows
        .iter()
        .filter(|row| row.prunable)
        .map(|row| row.slot)
        .collect();
    assert_eq!(surplus, [Some(second.slot), Some(third.slot)]);
}

#[test]
fn a_zero_limit_turns_surplus_deletion_off() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused64 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    host.max_slots.store(0, Ordering::SeqCst);
    let listing = ops::list(&pool, &host, true).expect("list");
    assert!(listing.rows.iter().all(|row| !row.prunable));
}

#[test]
fn a_failed_add_on_a_fresh_slot_rolls_the_slot_back() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let heads = fixture.main.join(".git/refs/heads/feature");
    fs::create_dir_all(&heads).expect("heads");
    fs::write(heads.join("x.lock"), "").expect("lock");
    let error = ops::add(&pool, &host, &me, &create("feature/x")).expect_err("ref locked");
    assert_eq!(error.code, ErrorCode::GitFailed);
    assert!(pool.record(1).is_none());
    assert!(!pool.slot_path(1).exists());
    assert!(listed(&fixture.main, &pool.slot_path(1)).is_none());
    fs::remove_file(heads.join("x.lock")).expect("unlock");
    let added = ops::add(&pool, &host, &me, &create("feature/x")).expect("retry");
    assert_eq!(added.slot, 1);
}

#[test]
fn an_untracked_bazel_named_file_makes_a_slot_dirty() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(first.path.join("bazel-notes.md"), "x").expect("notes");
    let never = || None;
    assert_eq!(
        git::files(&first.path, &never).expect("files"),
        git::Files::Dirty
    );
}

#[test]
fn a_branch_held_in_another_slot_is_an_error_but_the_same_session_gets_it_back() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let again = ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("again");
    assert!(again.reused);
    assert_eq!(again.base, None);
    assert_eq!(again.path, added.path);
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, ErrorCode::BranchHeld);
    assert!(refused.message.contains("slot 1"), "{}", refused.message);
    assert!(refused.message.contains("s1"), "{}", refused.message);
    assert!(
        refused.message.contains("pick another branch"),
        "{}",
        refused.message
    );
    assert!(refused.message.contains("--force"), "{}", refused.message);
}

#[test]
fn a_missing_branch_starts_from_the_default_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &existing("nope")).expect("started");
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["branch", "--show-current"]),
        "nope"
    );
    assert_eq!(added.base.as_deref(), Some("origin/main"));
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["rev-parse", "HEAD"]),
        dx_test_git::git_ok(&fixture.main, &fixture.main, &["rev-parse", "origin/main"])
    );
    let unknown = AddRequest {
        create: Some("origin/nope".to_owned()),
        ..existing("fresh")
    };
    let refused = ops::add(&pool, &host, &who("s2", 20), &unknown).expect_err("unknown base");
    assert!(refused.usage);
    assert_eq!(refused.code, ErrorCode::UnknownRef);
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["branch", "other"],
    ));
    let taken = ops::add(&pool, &host, &who("s1", 10), &create("other")).expect_err("exists");
    assert_eq!(taken.code, ErrorCode::BranchExists);
}

fn push_from(clone: &Path, file: (&str, &str), target: &str) -> String {
    fs::write(clone.join(file.0), file.1).expect("write");
    dx_test_git::commit_all(clone, clone, file.0);
    let refspec = format!("HEAD:refs/heads/{target}");
    drop(dx_test_git::git_ok(
        clone,
        clone,
        &["push", "--quiet", "origin", &refspec],
    ));
    dx_test_git::git_ok(clone, clone, &["rev-parse", "HEAD"])
}

#[test]
fn a_start_ref_that_moves_during_the_checkout_leaves_a_clean_slot() {
    for (remote, request, upstream) in [
        ("main", create("feature/a"), ""),
        ("feature/r", existing("feature/r"), "origin/feature/r"),
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let in_main = |args: &[&str]| dx_test_git::git_ok(&fixture.main, &fixture.main, args);
        let old = ops::add(&pool, &host, &me, &create("feature/old")).expect("old slot");
        let _released = ops::release(&pool, &host, &me, &old.path, false).expect("release");
        let clone = fixture.clone_origin();
        let _attributes = push_from(
            &clone,
            (".gitattributes", "moved.txt filter=move\n"),
            remote,
        );
        let start = push_from(&clone, ("moved.txt", "m\n"), remote);
        let later = push_from(&clone, ("later.txt", "l\n"), "later");
        let tracking = format!("refs/remotes/origin/{remote}");
        let smudge = format!("git update-ref {tracking} {later} && cat");
        drop(in_main(&["config", "filter.move.smudge", &smudge]));

        let added = ops::add(&pool, &host, &me, &request).expect("add");

        let in_slot = |args: &[&str]| dx_test_git::git_ok(&added.path, &added.path, args);
        assert_eq!(in_main(&["rev-parse", &tracking]), later, "{remote}");
        assert_eq!(in_slot(&["status", "--porcelain"]), "", "{remote}");
        assert_eq!(in_slot(&["rev-parse", "HEAD"]), start, "{remote}");
        let head = format!("refs/heads/{}", request.branch);
        assert_eq!(
            in_slot(&["for-each-ref", "--format=%(upstream:short)", &head]),
            upstream
        );
    }
}

#[test]
fn a_remote_branch_that_cannot_be_tracked_is_not_left_behind() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let old = ops::add(&pool, &host, &me, &create("feature/old")).expect("old slot");
    let _released = ops::release(&pool, &host, &me, &old.path, false).expect("release");
    let start = push_from(&fixture.clone_origin(), ("r.txt", "r\n"), "feature/r");
    let lock = fixture.main.join(".git/config.lock");
    fs::write(&lock, "").expect("lock");
    let refused = ops::add(&pool, &host, &me, &existing("feature/r")).expect_err("config locked");
    assert_eq!(refused.code, ErrorCode::GitFailed);
    fs::remove_file(&lock).expect("unlock");
    let added = ops::add(&pool, &host, &me, &existing("feature/r")).expect("retry");
    let in_slot = |args: &[&str]| dx_test_git::git_ok(&added.path, &added.path, args);
    assert_eq!(in_slot(&["rev-parse", "HEAD"]), start);
    assert_eq!(
        in_slot(&["rev-parse", "--abbrev-ref", "feature/r@{upstream}"]),
        "origin/feature/r"
    );
}

#[test]
fn a_reused_slot_drops_dx_drift_when_it_stays_on_the_same_commit() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    fs::create_dir_all(fixture.main.join(".dx")).expect("dx dir");
    commit_in(&fixture.main, ".dx/bazelrc");
    let old = ops::add(&pool, &host, &me, &from_head("feature/old")).expect("old slot");
    fs::write(old.path.join(".dx/bazelrc"), "rendered again\n").expect("drift");
    fs::write(old.path.join(".dx/BUILD.bazel"), "\n").expect("new render");
    drop(dx_test_git::git_ok(
        &old.path,
        &old.path,
        &["add", ".dx/BUILD.bazel"],
    ));
    let _released = ops::release(&pool, &host, &me, &old.path, true).expect("release");
    let added = ops::add(&pool, &host, &me, &from_head("feature/a")).expect("add");
    assert_eq!(added.path, old.path);
    assert_eq!(
        fs::read_to_string(added.path.join(".dx/bazelrc")).expect("bazelrc"),
        "n\n"
    );
    assert!(!added.path.join(".dx/BUILD.bazel").exists());
}

fn skipped(added: &ops::Added) -> Vec<&str> {
    added
        .warnings
        .iter()
        .filter(|warning| warning.code == NoticeCode::SlotSkipped)
        .map(|warning| warning.message.as_str())
        .collect()
}

#[test]
fn add_leaves_a_slot_that_cannot_switch_as_it_is_and_takes_another() {
    let fixture = Fixture::new();
    ignore_dx_local(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let old = ops::add(&pool, &host, &me, &from_head("feature/old")).expect("old slot");
    let _released = ops::release(&pool, &host, &me, &old.path, true).expect("release");
    let left = rebuilt_state(&old.path).join("junk.txt");
    dx_testing::write(&left, "left\n");
    let lock = index_lock(&old.path);
    fs::write(&lock, "").expect("lock");
    let tracked = old.path.join("a.txt");
    let before = fs::read_to_string(&tracked).expect("before");
    commit_in(&fixture.main, "a.txt");

    host.max_slots.store(1, Ordering::SeqCst);
    let full = ops::add(&pool, &host, &me, &from_head("feature/a")).expect_err("full");
    assert_eq!(full.code, ErrorCode::PoolFull);
    assert!(
        full.message.contains("skipped free slot 1: cannot switch")
            && full.message.contains("index.lock"),
        "{}",
        full.message
    );

    host.max_slots.store(0, Ordering::SeqCst);
    let other = ops::add(&pool, &host, &me, &from_head("feature/a")).expect("another slot");
    assert_ne!(other.path, old.path);
    let messages = skipped(&other);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("cannot switch"), "{messages:?}");
    assert_eq!(fs::read_to_string(&left).expect("kept"), "left\n");
    assert_eq!(fs::read_to_string(&tracked).expect("after"), before);
    assert!(!pool.record(old.slot).expect("record").held);

    fs::remove_file(&lock).expect("unlock");
    let again = ops::add(&pool, &host, &me, &from_head("feature/b")).expect("reuse");
    assert_eq!(again.path, old.path);
    assert!(!left.exists());
    assert_eq!(fs::read_to_string(&tracked).expect("switched"), "n\n");
}

fn index_lock(slot: &Path) -> PathBuf {
    git::admin_dir(slot).expect("git dir").join("index.lock")
}

#[test]
fn an_edit_that_an_index_flag_hides_keeps_the_slot() {
    for flag in ["--assume-unchanged", "--skip-worktree"] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let old = ops::add(&pool, &host, &me, &from_head("feature/old")).expect("old slot");
        let in_slot = |args: &[&str]| dx_test_git::git_ok(&old.path, &old.path, args);
        let edited = old.path.join("a.txt");
        drop(in_slot(&["update-index", flag, "a.txt"]));
        fs::write(&edited, "mine\n").expect("edit");
        assert_eq!(in_slot(&["status", "--porcelain"]), "", "{flag}");

        let refused = ops::release(&pool, &host, &me, &old.path, false).expect_err(flag);
        assert_eq!(refused.code, ErrorCode::DirtySlot, "{flag}");

        let _released = ops::release(&pool, &host, &me, &old.path, true).expect("release");
        let other = ops::add(&pool, &host, &me, &from_head("feature/a")).expect("another slot");
        assert_ne!(other.path, old.path, "{flag}");
        assert_eq!(fs::read_to_string(&edited).expect("kept"), "mine\n");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_hidden_edit_of_a_file_whose_name_is_not_utf8_keeps_the_slot() {
    let fixture = Fixture::new();
    let name = odd_file(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &from_head("feature/a")).expect("slot");
    let _marked = git::run_with_input(
        &slot.path,
        &["update-index", "--assume-unchanged", "-z", "--stdin"],
        name.as_encoded_bytes(),
    )
    .expect("mark");
    fs::write(slot.path.join(&name), "mine\n").expect("edit");
    assert_eq!(
        dx_test_git::git_ok(&slot.path, &slot.path, &["status", "--porcelain"]),
        ""
    );
    let refused = ops::release(&pool, &host, &me, &slot.path, false).expect_err("hidden edit");
    assert_eq!(refused.code, ErrorCode::DirtySlot);
}

#[test]
fn a_sparse_slot_is_reused() {
    let fixture = Fixture::new();
    commit_in(&fixture.main, "b.txt");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let old = ops::add(&pool, &host, &me, &from_head("feature/old")).expect("old slot");
    drop(dx_test_git::git_ok(
        &old.path,
        &old.path,
        &["sparse-checkout", "set", "--no-cone", "/a.txt"],
    ));
    assert!(!old.path.join("b.txt").exists());
    let _released = ops::release(&pool, &host, &me, &old.path, true).expect("release");
    let again = ops::add(&pool, &host, &me, &from_head("feature/a")).expect("add");
    assert_eq!(again.path, old.path);
}

fn commit_that_no_slot_can_check_out(fixture: &Fixture) {
    fs::write(
        fixture.main.join(".gitattributes"),
        "broken.txt filter=broken\n",
    )
    .expect("attributes");
    fs::write(fixture.main.join("broken.txt"), "b\n").expect("file");
    dx_test_git::commit_all(&fixture.main, &fixture.main, "broken");
    for (key, value) in [("smudge", "false"), ("required", "true")] {
        let name = format!("filter.broken.{key}");
        drop(git_in(&fixture.main, &["config", name.as_str(), value]));
    }
}

#[test]
fn a_failed_add_never_deletes_the_slot_that_another_add_takes_meanwhile() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    commit_that_no_slot_can_check_out(&fixture);
    let mut racer = pool.clone();
    racer.lock_wait = Duration::ZERO;
    let (sender, receiver) = mpsc::channel();
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
        let other = FakeHost::new();
        other.live(20);
        let outcome = ops::add(&racer, &other, &who("s2", 20), &create("feature/b"));
        sender.send(outcome).expect("send");
    }));

    let failed =
        ops::add(&pool, &host, &who("s1", 10), &from_head("feature/x")).expect_err("no checkout");

    assert_eq!(failed.code, ErrorCode::GitFailed, "{}", failed.message);
    match receiver.recv().expect("second add") {
        Ok(added) => assert!(added.path.join(".git").exists(), "slot {}", added.slot),
        Err(refused) => assert_eq!(refused.code, ErrorCode::PoolBusy, "{}", refused.message),
    }
    let next = ops::add(&pool, &host, &who("s2", 20), &create("feature/c")).expect("add");
    assert!(next.path.join(".git").exists());
}

#[test]
fn a_second_add_of_the_same_holder_gets_the_slot_only_once_the_first_add_is_done_with_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let request = create("feature/a");
    let slot = ops::add(&pool, &host, &me, &request).expect("add");
    let add_after_the_fetch = || {
        let lock = pool.lock().expect("lock");
        ops::lease_locked(&pool, &host, &me, &request, &[], Vec::new(), lock.into())
    };

    let first_add = pool.try_quiet(slot.slot).expect("quiet").expect("free");
    for second in [ops::add(&pool, &host, &me, &request), add_after_the_fetch()] {
        let refused = second.expect_err("the first add can still delete the slot");
        assert_eq!(refused.code, ErrorCode::SlotBusy, "{}", refused.message);
    }
    drop(first_add);

    let running = run_dx_at(&pool, &host, &slot.path);
    for second in [ops::add(&pool, &host, &me, &request), add_after_the_fetch()] {
        let same = second.expect("a dx command in the slot does not delete it");
        assert!(same.reused);
        assert_eq!(same.path, slot.path);
    }
    finish_dx_at(&host, running);
}

#[test]
fn a_slot_that_a_failed_add_freed_while_another_add_waited_is_not_handed_out() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.live(20);
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let seen = pool.record(slot.slot).expect("record");
    let given_back = || ops::give_back(&pool, &host, &me, &seen, Vec::new()).expect("lock");
    assert_eq!(given_back().expect("still held").path, slot.path);

    let mut freed = seen.clone();
    freed.free();
    pool.write(&freed).expect("the first add fails");

    assert!(given_back().is_none());
    let refused = ops::adopt(
        &pool,
        &host,
        &who("s2", 20),
        &seen,
        seen.last_used,
        &mut Vec::new(),
    )
    .expect_err("took over a free slot");
    assert_eq!(refused.code, ErrorCode::LeaseChanged, "{}", refused.message);
    assert!(!pool.record(slot.slot).expect("record").held);
}

fn register_worktree_without_a_directory(main: &Path, path: &Path) {
    let shown = path.to_str().expect("utf8");
    drop(dx_test_git::git_ok(
        main,
        main,
        &["worktree", "add", "--quiet", "--detach", shown],
    ));
    dx_process::remove_tree(path).expect("removed");
}

#[test]
fn a_worktree_that_another_process_adds_during_the_sweep_keeps_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.main.with_file_name("sweep-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let _orphan = orphan_base(&host, &roots, "orphan", &fixture.cache.join("gone"));
    let main = fixture.main.clone();
    let theirs = pool.slot_path(1);
    *host.on_scan.lock().expect("hook") = Some(Box::new(move || {
        register_worktree_without_a_directory(&main, &theirs);
    }));

    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");

    assert!(host.on_scan.lock().expect("hook").is_none());
    assert_eq!(added.slot, 2);
    assert!(listed(&fixture.main, &pool.slot_path(1)).is_some());
}

#[test]
fn a_worktree_that_another_process_adds_before_a_retry_keeps_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let free = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _released = ops::release(&pool, &host, &me, &free.path, true).expect("release");
    host.live(20);
    let main = fixture.main.clone();
    let theirs = pool.slot_path(2);
    let entered = free.path.clone();
    *host.on_alive_check.lock().expect("hook") = Some((
        20,
        Box::new(move |seen| {
            seen.occupied.lock().expect("occupied").push(entered);
            register_worktree_without_a_directory(&main, &theirs);
        }),
    ));
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});

    let added = hook::create(&pool, &host, &who("s2", 20), &input).expect("create");

    assert!(host.on_alive_check.lock().expect("hook").is_none());
    assert_eq!((free.slot, added.slot), (1, 3));
    assert!(listed(&fixture.main, &pool.slot_path(2)).is_some());
}

#[test]
fn a_new_slot_never_takes_a_number_whose_lock_is_held() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let running = run_dx_in(&pool, 1);
    let second = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    assert_eq!(second.slot, 2);
    drop(running);
    let first = ops::add(&pool, &host, &me, &create("feature/b")).expect("add");
    assert_eq!(first.slot, 1);
}

#[test]
fn only_the_lease_that_made_a_slot_removes_it_and_only_under_the_pool_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
    let failed = pool.record(first.slot).expect("record");
    fs::remove_dir_all(&first.path).expect("git removes what it cannot check out");
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("b");
    assert_eq!(second.slot, first.slot);
    ops::remove_fresh_slot(&pool, &host, &failed).expect("not its slot");
    assert!(second.path.join(".git").exists());

    let own = pool.record(second.slot).expect("record");
    let mut impatient = pool.clone();
    impatient.lock_wait = Duration::ZERO;
    let held = pool.lock().expect("lock");
    let busy = ops::remove_fresh_slot(&impatient, &host, &own).expect_err("locked");
    assert_eq!(busy.code, ErrorCode::PoolBusy);
    assert!(second.path.join(".git").exists());
    drop(held);
    ops::remove_fresh_slot(&pool, &host, &own).expect("its own slot");
    assert!(!second.path.exists());
    assert!(pool.record(second.slot).is_none());
}

#[test]
fn a_commit_no_slot_can_check_out_stops_add_after_a_second_slot() {
    for (max, code) in [(0, ErrorCode::GitFailed), (3, ErrorCode::SlotUnclean)] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(10);
        let me = who("s1", 10);
        let slots = three_free_slots(&pool, &host, &me);
        host.max_slots.store(max, Ordering::SeqCst);
        commit_that_no_slot_can_check_out(&fixture);

        let refused = ops::add(&pool, &host, &me, &from_head("feature/x")).expect_err("no slot");

        assert_eq!(refused.code, code, "{}", refused.message);
        assert!(
            refused.message.contains("skipped free slot"),
            "{}",
            refused.message
        );
        let touched = slots
            .iter()
            .filter(|slot| keep(&host, &pool.main, &slot.path).is_some())
            .count();
        assert!(touched < slots.len(), "{max}: every slot is half switched");
    }
}

#[test]
fn add_prefers_the_free_slot_with_the_same_bazel_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let same = ops::add(&pool, &host, &me, &create("feature/same")).expect("same lock");
    fs::write(fixture.main.join("MODULE.bazel.lock"), "{\"a\": 1}\n").expect("lock");
    dx_test_git::commit_all(&fixture.main, &fixture.main, "lock");
    let other = ops::add(&pool, &host, &me, &from_head("feature/other")).expect("other lock");
    for added in [&same, &other] {
        let _released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        host.advance(10);
    }
    let added = ops::add(&pool, &host, &me, &create("feature/new")).expect("new");
    assert_eq!(added.slot, same.slot);
}

#[test]
fn add_prefers_the_free_slot_with_the_fewest_files_to_change() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = dx_test_git::git_ok(&fixture.main, &fixture.main, &["rev-parse", "HEAD"]);
    fs::write(fixture.main.join("b.txt"), "b\n").expect("write");
    dx_test_git::commit_all(&fixture.main, &fixture.main, "b");
    let near = ops::add(&pool, &host, &me, &from_head("feature/near")).expect("near");
    let mut older = create("feature/far");
    older.create = Some(first.trim().to_owned());
    let far = ops::add(&pool, &host, &me, &older).expect("far");
    for added in [&near, &far] {
        let _released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        host.advance(10);
    }
    let added = ops::add(&pool, &host, &me, &from_head("feature/new")).expect("new");
    assert_eq!(added.slot, near.slot);
}

#[test]
fn a_reused_slot_starts_from_the_head_of_the_main_checkout() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let old = ops::add(&pool, &host, &me, &create("feature/old")).expect("old slot");
    let _released = ops::release(&pool, &host, &me, &old.path, false).expect("release");
    fs::write(fixture.main.join("b.txt"), "b\n").expect("write");
    dx_test_git::commit_all(&fixture.main, &fixture.main, "b");
    let added = ops::add(&pool, &host, &me, &from_head("feature/a")).expect("add");
    assert_eq!(added.path, old.path);
    assert_eq!(
        dx_test_git::git_ok(&added.path, &added.path, &["rev-parse", "HEAD"]),
        dx_test_git::git_ok(&fixture.main, &fixture.main, &["rev-parse", "HEAD"])
    );
}

#[test]
fn default_base_skips_an_origin_head_whose_target_is_gone() {
    let fixture = Fixture::new();
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/master",
        ],
    ));
    let base = git::Refs::read(&fixture.main, &[])
        .and_then(|refs| refs.default_base())
        .expect("falls back to main");
    assert_eq!(base.name, "origin/main");
}

#[test]
fn default_base_refuses_when_origin_head_and_the_candidates_are_gone() {
    let fixture = Fixture::new();
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/master",
        ],
    ));
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["update-ref", "-d", "refs/remotes/origin/main"],
    ));
    let refused = git::Refs::read(&fixture.main, &[])
        .and_then(|refs| refs.default_base())
        .expect_err("no default branch");
    assert_eq!(refused.code, ErrorCode::NoDefaultBranch);
}

#[test]
fn branch_names_are_the_ones_git_accepts() {
    for name in [
        "a",
        "a-",
        "a]",
        "a{b",
        "@",
        "@a",
        "a@",
        "\u{e9}",
        "a/HEAD",
        "refs/heads/a",
        "feature/a.b",
    ] {
        assert!(git::is_branch_name(name), "{name:?}");
    }
    for name in [
        "", "-", "-x", "HEAD", "@{-1}", "a@{b", "a b", "a\tb", "a\u{7f}", "a.lock", "a/b.lock",
        "a.lock/b", ".a", "a/.b", "a.", "a..b", "/a", "a/", "a//b", "a~", "a^", "a:", "a?", "a*",
        "a[", "a\\b",
    ] {
        assert!(!git::is_branch_name(name), "{name:?}");
    }
}

#[test]
fn two_concurrent_adds_get_different_slots() {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    host.live(100);
    host.live(101);
    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = (0..2u32)
            .map(|n| {
                let pool = fixture.pool();
                let shared_host = &host;
                scope.spawn(move || {
                    let who = who(&format!("s{n}"), 100 + n);
                    ops::add(&pool, shared_host, &who, &create(&format!("feature/{n}")))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("joins"))
            .collect()
    });
    let mut slots: Vec<u32> = results
        .into_iter()
        .map(|result| result.expect("add").slot)
        .collect();
    slots.sort_unstable();
    assert_eq!(slots, vec![1, 2]);
}

#[test]
fn the_slot_that_last_held_a_branch_is_picked_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    for path in [&left_value.path, &right_value.path] {
        let branch = dx_test_git::git_ok(path, path, &["branch", "--show-current"]);
        drop(dx_test_git::git_ok(
            path,
            path,
            &["push", "--quiet", "-u", "origin", &branch],
        ));
    }
    let _unused89 = ops::release(&pool, &host, &me, &left_value.path, false).expect("release a");
    host.advance(10);
    let _unused90 = ops::release(&pool, &host, &me, &right_value.path, false).expect("release b");
    let again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("again");
    assert_eq!(
        again.slot, left_value.slot,
        "a was freed first, but it held the branch"
    );
    let other = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(other.slot, right_value.slot);
}

#[test]
fn an_add_that_fails_before_picking_a_slot_drops_nothing() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let _unused110 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    let base = output_base(&roots, "a", &left_value.path);
    host.script_space(&[LOW, LOW, OK]);
    let request = AddRequest {
        create: Some("origin/no-such-branch".to_owned()),
        ..create("feature/b")
    };
    let _refusal = ops::add(&pool, &host, &me, &request).expect_err("refused");
    assert!(
        !emptied(&base),
        "no slot was picked, so nothing is reclaimed"
    );
}

#[test]
fn add_deletes_free_slots_idle_for_thirty_days() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused123 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    let _unused124 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    host.advance(31 * DAY);
    let ch = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    let slots: Vec<u32> = pool.records().iter().map(|record| record.slot).collect();
    assert_eq!(slots, vec![ch.slot]);
    let leftover = if ch.slot == left_value.slot {
        &right_value.path
    } else {
        &left_value.path
    };
    assert!(!leftover.exists());
}

#[test]
fn new_branches_start_from_the_default_branch_of_origin() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let origin_clone = fixture.clone_origin();
    fs::write(origin_clone.join("new.txt"), "n\n").expect("write");
    dx_test_git::commit_all(&origin_clone, &origin_clone, "newer");
    drop(dx_test_git::git_ok(
        &origin_clone,
        &origin_clone,
        &["push", "--quiet", "origin", "main"],
    ));
    let added = ops::add(
        &pool,
        &host,
        &who("s1", 10),
        &AddRequest {
            branch: "feature/fresh".to_owned(),
            create: None,
            force: false,
            unclaimed: false,
        },
    )
    .expect("add");
    assert!(
        added.path.join("new.txt").is_file(),
        "fetched before branching"
    );
}

#[test]
fn worktreeinclude_files_are_copied_into_the_slot() {
    let fixture = Fixture::new();
    fs::write(fixture.main.join(".gitignore"), ".env\n").expect("ignore");
    fs::write(fixture.main.join(".worktreeinclude"), ".env\n").expect("include");
    dx_test_git::commit_all(&fixture.main, &fixture.main, "include");
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["push", "--quiet", "origin", "main"],
    ));
    fs::write(fixture.main.join(".env"), "SECRET=1\n").expect("env");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(
        fs::read_to_string(added.path.join(".env")).expect("copied"),
        "SECRET=1\n"
    );
}

#[test]
fn unchanged_included_files_that_git_would_quote_do_not_block_a_release() {
    let fixture = Fixture::new();
    include_files(&fixture, "my settings.env\n\u{e9}.env\n");
    fs::write(fixture.main.join("my settings.env"), "A=1\n").expect("spaced");
    fs::write(fixture.main.join("\u{e9}.env"), "B=1\n").expect("accented");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    assert!(added.path.join("\u{e9}.env").is_file(), "copied");
    let released = ops::release(&pool, &host, &me, &added.path, false).expect("release");
    assert!(!released.already_free);
}

#[test]
fn a_new_slot_gets_user_bazelrc_after_its_slot_settings_without_its_output_base() {
    let stale = "# dx: worktree slot settings begin\nstartup --max_idle_secs=7\n# dx: worktree slot settings end\n";
    for main_rc in [MAIN_BAZELRC.to_owned(), format!("{stale}{MAIN_BAZELRC}")] {
        let fixture = Fixture::new();
        ignore_user_bazelrc(&fixture);
        fs::write(fixture.main.join("user.bazelrc"), &main_rc).expect("bazelrc");
        let pool = fixture.pool();
        let host = FakeHost::new();
        let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
        assert!(!added.reused);
        assert_eq!(
            fs::read_to_string(added.path.join("user.bazelrc")).expect("copied"),
            with_slot_settings(SLOT_BAZELRC),
            "{main_rc}"
        );
        assert_eq!(
            *host.slot_rc_reads.lock().expect("reads"),
            [SLOT_BAZELRC],
            "the slot settings come from the user's own lines"
        );
    }
}

#[test]
fn a_reused_slot_gets_user_bazelrc_back_after_its_clean() {
    let fixture = Fixture::new();
    ignore_user_bazelrc(&fixture);
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
    let _unused145 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::remove_file(first.path.join("user.bazelrc")).expect("drop the copy");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("add b");
    assert_eq!(second.path, first.path);
    assert_eq!(
        fs::read_to_string(second.path.join("user.bazelrc")).expect("copied"),
        with_slot_settings(SLOT_BAZELRC)
    );
}

#[test]
fn adding_a_held_branch_again_rewrites_its_slot_settings_and_keeps_the_user_lines() {
    let begin = "# dx: worktree slot settings begin\n";
    let end = "# dx: worktree slot settings end\n";
    let fresh = "startup --max_idle_secs=900";
    let mine = "build --config=mine\n";
    let stale = format!("{begin}startup --max_idle_secs=7\n{end}{mine}");
    let settled = format!("{begin}{fresh}\n{end}{mine}");
    let only_settings = format!("{begin}{fresh}\n{end}");
    let unclosed = format!("{begin}startup --max_idle_secs=7\n{mine}");
    for (slot_rc, want) in [
        (Some(mine.to_owned()), Ok(settled.clone())),
        (Some(stale), Ok(settled)),
        (None, Ok(only_settings)),
        (Some(unclosed.clone()), Err(unclosed)),
    ] {
        let fixture = Fixture::new();
        ignore_user_bazelrc(&fixture);
        fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let copy = first.path.join("user.bazelrc");
        match &slot_rc {
            Some(text) => fs::write(&copy, text).expect("edit"),
            None => fs::remove_file(&copy).expect("drop"),
        }
        *host.slot_rc.lock().expect("slot rc") = vec![fresh.to_owned()];
        let again = ops::add(&pool, &host, &me, &existing("feature/a"));
        let found = fs::read_to_string(&copy).expect("copy");
        match want {
            Ok(text) => {
                let again = again.expect("add again");
                assert!(again.reused, "{slot_rc:?}");
                assert_eq!(again.path, first.path, "{slot_rc:?}");
                assert_eq!(found, text, "{slot_rc:?}");
            }
            Err(text) => {
                assert_eq!(again.expect_err("unclosed").code, ErrorCode::IoFailed);
                assert_eq!(found, text, "{slot_rc:?}");
            }
        }
    }
}

#[test]
fn an_unclosed_slot_settings_block_fails_add_and_keeps_the_slot() {
    let unclosed = format!("# dx: worktree slot settings begin\n{MAIN_BAZELRC}");
    let fixture = Fixture::new();
    ignore_user_bazelrc(&fixture);
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::write(first.path.join("user.bazelrc"), &unclosed).expect("edit");
    assert!(keep(&host, &pool.main, &first.path).is_some());
    fs::write(fixture.main.join("user.bazelrc"), &unclosed).expect("main");
    let refused = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("unclosed");
    assert_eq!(refused.code, ErrorCode::IoFailed);
}

fn free_slot_without_user_bazelrc(fixture: &Fixture, host: &FakeHost, me: &Who) -> PathBuf {
    let pool = fixture.pool();
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("main");
    let old = ops::add(&pool, host, me, &create("feature/old")).expect("old slot");
    let _released = ops::release(&pool, host, me, &old.path, true).expect("release");
    fs::remove_file(old.path.join("user.bazelrc")).expect("drop the copy");
    old.path
}

#[test]
fn an_add_that_cannot_copy_the_included_files_leaves_the_branch_as_it_was() {
    let unclosed = format!("# dx: worktree slot settings begin\n{MAIN_BAZELRC}");
    for (reuse, request, existed) in [
        (true, create("feature/new"), false),
        (true, existing("feature/remote"), false),
        (true, existing("feature/local"), true),
        (false, create("feature/new"), false),
        (false, existing("feature/local"), true),
    ] {
        let shown = format!("reuse {reuse}, {}", request.branch);
        let fixture = Fixture::new();
        include_files(&fixture, ".env\nuser.bazelrc\n");
        fs::write(fixture.main.join(".env"), "A=1\n").expect("env");
        let in_main = |args: &[&str]| git_in(&fixture.main, args);
        drop(in_main(&[
            "push",
            "--quiet",
            "origin",
            "main:feature/remote",
        ]));
        drop(in_main(&["switch", "--quiet", "-c", "feature/local"]));
        commit_in(&fixture.main, "local.txt");
        drop(in_main(&["switch", "--quiet", "main"]));
        let tip = || in_main(&["for-each-ref", &format!("refs/heads/{}", request.branch)]);
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let old = reuse.then(|| free_slot_without_user_bazelrc(&fixture, &host, &me));
        let before = tip();
        assert_eq!(!before.is_empty(), existed, "{shown}");

        fs::write(fixture.main.join("user.bazelrc"), &unclosed).expect("main");
        let failed = ops::add(&pool, &host, &me, &request).expect_err(&shown);
        assert_eq!(failed.code, ErrorCode::IoFailed, "{shown}: {failed}");
        assert_eq!(tip(), before, "{shown}");
        if let Some(path) = &old {
            assert_eq!(git::current_branch(path), None, "{shown}");
            assert!(!path.join(".env").exists(), "{shown}");
        }

        fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("main");
        let again = ops::add(&pool, &host, &me, &request).expect(&shown);
        assert_eq!(
            git::current_branch(&again.path),
            Some(request.branch.clone())
        );
        assert!(again.path.join(".env").exists(), "{shown}");
        if let Some(path) = old {
            assert_eq!(again.path, path, "{shown}");
        }
    }
}

#[test]
fn a_main_checkout_without_user_bazelrc_gives_a_slot_only_its_slot_settings() {
    for (ignored, settings, want) in [
        (
            true,
            vec![SLOT_RC_LINE.to_owned()],
            Some(with_slot_settings("")),
        ),
        (true, Vec::new(), None),
        (false, vec![SLOT_RC_LINE.to_owned()], None),
    ] {
        let fixture = Fixture::new();
        if ignored {
            ignore_user_bazelrc(&fixture);
        } else {
            include_files(&fixture, ".env\n");
        }
        let pool = fixture.pool();
        let host = FakeHost::new();
        *host.slot_rc.lock().expect("slot rc") = settings;
        let me = who("s1", 10);
        let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let copy = added.path.join("user.bazelrc");
        assert_eq!(fs::read_to_string(&copy).ok(), want, "ignored: {ignored}");
        let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        assert_eq!(
            keep(&host, &pool.main, &added.path),
            None,
            "ignored: {ignored}"
        );
    }
}

#[test]
fn a_slot_that_does_not_ignore_user_bazelrc_gets_no_copy() {
    let fixture = Fixture::new();
    include_files(&fixture, ".env\n");
    fs::write(fixture.main.join(".env"), "A=1\n").expect("env");
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("add again");
    assert!(added.path.join(".env").is_file());
    assert!(!added.path.join("user.bazelrc").exists());
}

#[test]
fn add_never_leases_a_slot_that_failed_to_delete() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let _unused230 = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    let me = who("s2", 11);
    let again = ops::add(&pool, &host, &me, &create("feature/a2")).expect("add");
    assert_ne!(again.slot, slot.slot, "the broken slot is not leased");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.unstick();
    let other = ops::add(&pool, &host, &me, &create("feature/b")).expect("add after");
    assert_ne!(other.slot, slot.slot);
    assert!(!path.exists(), "add deletes the broken slot once it can");
    assert!(pool.record(slot.slot).is_none());
}

const IN_USE: [(Blocker, &str); 3] = [
    (Blocker::Occupied, "in use"),
    (Blocker::Doubtful, "in use"),
    (Blocker::Blind, "in use"),
];

const WITH_WORK: [(Blocker, &str); 5] = [
    (Blocker::Dirty, "dirty"),
    (Blocker::Ignored, "ignored files"),
    (Blocker::NoGit, "no checkout"),
    (Blocker::Operation, "operation in progress"),
    (Blocker::Unpushed, "unpushed"),
];

fn assert_prune_keeps(cases: &[(Blocker, &str)]) {
    for &(blocker, reason) in cases {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let (_first, kept) = stale_pair(&pool, &host);
        let slot = pool.slot_of(&kept).expect("slot");
        block(&host, &kept, blocker);
        let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
        let skipped: Vec<(u32, &str)> = pruned
            .skipped_slots
            .iter()
            .filter(|skipped| skipped.slot == slot)
            .map(|skipped| (skipped.slot, skipped.reason.as_ref()))
            .collect();
        assert_eq!(skipped, vec![(slot, reason)], "{blocker:?}");
        assert!(kept.exists(), "{blocker:?}");
        assert!(pool.record(slot).is_some(), "{blocker:?}");
    }
}

fn assert_add_keeps(cases: &[(Blocker, &str)]) {
    for &(blocker, _reason) in cases {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let (first, kept) = stale_pair(&pool, &host);
        let slot = pool.slot_of(&kept).expect("slot");
        block(&host, &kept, blocker);
        let again = ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("a");
        assert_eq!(again.path, first, "{blocker:?}");
        assert!(kept.exists(), "{blocker:?}");
        assert!(pool.record(slot).is_some(), "{blocker:?}");
    }
}

#[test]
fn prune_keeps_a_slot_in_use() {
    assert_prune_keeps(&IN_USE);
}

#[test]
fn prune_keeps_a_slot_with_work_in_it() {
    assert_prune_keeps(&WITH_WORK);
}

#[test]
fn add_keeps_a_slot_in_use() {
    assert_add_keeps(&IN_USE);
}

#[test]
fn add_keeps_a_slot_with_work_in_it() {
    assert_add_keeps(&WITH_WORK);
}

#[test]
fn a_broken_slot_in_use_is_not_deleted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let _unused = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.unstick();
    host.occupy(&path.join("src"));
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune again");
    assert_eq!(pruned.skipped_slots.len(), 1);
    assert_eq!(pruned.skipped_slots[0].reason, "in use");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.vacate();
    let _unused2 = ops::prune(&pool, &host, true, false, None).expect("prune once free");
    assert!(pool.record(slot.slot).is_none());
}

#[test]
fn a_slot_that_failed_to_delete_counts_against_the_limit_until_it_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (slot, path, _base) = idle_slot_with_base(&fixture, &host, &pool);
    host.stick(&path);
    let _unused = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert!(pool.record(slot.slot).expect("record").health.broken);
    host.max_slots.store(2, Ordering::SeqCst);
    host.live(11);
    let me = who("s2", 11);
    let _held = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let full = ops::add(&pool, &host, &me, &create("feature/c")).expect_err("full");
    assert_eq!(full.code, ErrorCode::PoolFull);
    assert_eq!(pool.records().len(), 2);
    host.unstick();
    let _added = ops::add(&pool, &host, &me, &create("feature/c")).expect("c");
    assert_eq!(pool.records().len(), 2);
    assert!(
        pool.record(slot.slot)
            .is_none_or(|record| !record.health.broken)
    );
}

#[test]
fn the_files_dx_renders_do_not_keep_a_slot() {
    for committed in [false, true] {
        let fixture = Fixture::new();
        if committed {
            commit_in(&fixture.main, state::PRESET);
            drop(dx_test_git::git_ok(
                &fixture.main,
                &fixture.main,
                &["push", "--quiet", "origin", "HEAD:main"],
            ));
        } else {
            ignore_dx_local(&fixture);
        }
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(10);
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("preset/a")).expect("a");
        fs::create_dir_all(first.path.join(state::DX_DIR)).expect("dx dir");
        for file in state::RENDERED {
            fs::write(first.path.join(file), "generated\n").expect(file);
        }
        assert_eq!(
            keep(&host, &pool.main, &first.path),
            None,
            "dx rewrites these files on its next run, committed preset: {committed}"
        );
        let released = ops::release(&pool, &host, &me, &first.path, false).expect("release");
        assert!(!released.already_free);
    }
}

fn assert_reuse_keeps(cases: [Leftover; 3]) {
    let fixture = Fixture::new();
    ignore_user_bazelrc(&fixture);
    ignore_dx_local(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let local = |slot: &Path, name: &str| {
        let file = state::local_dir(slot).join(name);
        fs::create_dir_all(file.parent().expect("parent")).expect("local");
        fs::write(file, "x").expect("entry");
    };
    for (index, leftover) in cases.into_iter().enumerate() {
        fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
        let first = ops::add(&pool, &host, &me, &create(&format!("case-{index}/a"))).expect("a");
        for name in [
            state::SYNC_LOCK,
            state::SYNC_TARGETS,
            state::REMOTE_CACHE_LAST_RUN,
        ] {
            local(&first.path, name);
        }
        let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
        assert_eq!(
            keep(&host, &pool.main, &first.path),
            None,
            "case {index}: dx state and an unchanged include copy are disposable"
        );
        match leftover {
            Leftover::Local(name) => local(&first.path, name),
            Leftover::Copy(text) => {
                fs::write(first.path.join("user.bazelrc"), text).expect("edit");
            }
            Leftover::MainCopyGone => {
                fs::remove_file(fixture.main.join("user.bazelrc")).expect("gone");
            }
        }
        let again = ops::add(&pool, &host, &me, &create(&format!("case-{index}/b"))).expect("b");
        assert_ne!(again.path, first.path, "case {index}");
        let _unused1 = ops::release(&pool, &host, &me, &again.path, true).expect("release b");
        assert!(
            keep(&host, &pool.main, &first.path).is_some(),
            "case {index}"
        );
        assert!(first.path.join("user.bazelrc").exists(), "case {index}");
    }
}

#[test]
fn reuse_keeps_user_data_under_dx_local() {
    assert_reuse_keeps([
        Leftover::Local(state::FUZZ),
        Leftover::Local("fuzz/notes"),
        Leftover::Local("advisory/2026-01-01/osv.json"),
    ]);
}

#[test]
fn reuse_keeps_local_settings_and_timings() {
    assert_reuse_keeps([
        Leftover::Local(state::REMOTE_CACHE_RC),
        Leftover::Local(state::LAUNCHER),
        Leftover::Local(state::TIMINGS),
    ]);
}

#[test]
fn reuse_keeps_edited_include_copies() {
    assert_reuse_keeps([
        Leftover::Copy("common --config=mine\n"),
        Leftover::Copy(MAIN_BAZELRC),
        Leftover::MainCopyGone,
    ]);
}

#[test]
fn reuse_keeps_a_slot_with_a_real_directory_named_like_a_bazel_link() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    let workspace = first
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("slot name");
    for name in [
        "bazel-bin",
        "bazel-out",
        "bazel-testlogs",
        &format!("bazel-{workspace}"),
    ] {
        let dir = first.path.join(name);
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("result"), "x").expect("file");
        assert!(keep(&host, &pool.main, &first.path).is_some(), "{name}");
        fs::remove_dir_all(&dir).expect("clear");
    }
}

#[test]
fn an_add_during_a_slot_deletion_waits_for_the_pool() {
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
    let mut racer = pool.clone();
    racer.lock_wait = Duration::ZERO;
    let (sender, receiver) = mpsc::channel();
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
        let other = FakeHost::new();
        other.live(20);
        let outcome = ops::add(&racer, &other, &who("s2", 20), &create("feature/b"))
            .map(|lease| lease.slot)
            .map_err(|error| error.code);
        sender.send(outcome).expect("send");
    }));
    let applied = ops::prune(&pool, &host, true, true, None).expect("apply");
    assert!(
        applied.skipped_bases.is_empty(),
        "{:?}",
        applied.skipped_bases
    );
    assert!(emptied(&base));
    assert_eq!(receiver.recv().expect("raced"), Err(ErrorCode::PoolBusy));
    assert!(!slot_held(&pool, &added.path));
}

#[test]
fn bazel_links_do_not_make_a_slot_dirty_and_survive_reuse() {
    let fixture = Fixture::new();
    ignore_dx_local(&fixture);
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let target = fixture.cache.join("out");
    fs::create_dir_all(&target).expect("target");
    fs::write(target.join("app"), "x").expect("output");
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    link_dir(&target, &first.path.join("bazel-bin")).expect("link");
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(
        listing.rows.iter().all(|row| row.reason != Some("dirty")),
        "{listing:?}"
    );
    let _unused65 =
        ops::release(&pool, &host, &me, &first.path, false).expect("release with bazel link");
    if let Err(error) = link_dir(&target, &first.path.join("bazel-bin")) {
        assert_eq!(error.kind(), ErrorKind::AlreadyExists, "relink: {error}");
    }
    fs::create_dir_all(rebuilt_state(&first.path)).expect("state");
    fs::write(rebuilt_state(&first.path).join("junk.txt"), "x").expect("junk");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("reuse");
    assert_eq!(second.slot, first.slot);
    assert!(second.path.join("bazel-bin").exists(), "link kept");
    assert!(!rebuilt_state(&second.path).exists(), "junk cleaned");
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::fs::Permissions;
    use std::os::unix::fs::symlink;

    #[test]
    fn reuse_keeps_a_free_slot_with_an_untracked_tree() {
        use std::os::unix::fs::PermissionsExt as _;
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let _unused66 = ops::release(&pool, &host, &me, &first.path, false).expect("release");
        let locked = first.path.join("scratch_d").join("o3");
        fs::create_dir_all(&locked).expect("scratch");
        fs::write(locked.join("out.txt"), "x").expect("output");
        fs::set_permissions(&locked, Permissions::from_mode(0o555)).expect("read-only");
        let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("next slot");
        assert_ne!(second.slot, first.slot);
        assert!(locked.join("out.txt").exists(), "untracked tree kept");
        fs::set_permissions(&locked, Permissions::from_mode(0o755)).expect("writable");
    }

    #[test]
    fn reuse_cleans_read_only_ignored_trees_and_keeps_bazel_links() {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let path = free_slot_with_read_only_ignored_tree(&fixture, &pool, &host, &me);
        let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("reuse");
        assert_eq!(second.path, path);
        assert!(
            !rebuilt_state(&path).exists(),
            "read-only ignored tree cleaned"
        );
        assert!(path.join("bazel-bin").exists(), "link kept");
        assert!(
            second
                .warnings
                .iter()
                .all(|warning| warning.code != NoticeCode::SlotSkipped)
        );
    }

    #[test]
    fn reuse_skips_a_free_slot_it_cannot_clean() {
        use std::os::unix::fs::PermissionsExt as _;
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let path = free_slot_with_read_only_ignored_tree(&fixture, &pool, &host, &me);
        host.stick(&path.join(state::CACHE_DIR));
        let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("next slot");
        assert_ne!(second.path, path);
        let skipped: Vec<&ops::Warning> = second
            .warnings
            .iter()
            .filter(|warning| warning.code == NoticeCode::SlotSkipped)
            .collect();
        assert_eq!(skipped.len(), 1, "{:?}", second.warnings);
        assert!(
            skipped[0].message.contains("cannot be deleted"),
            "{}",
            skipped[0].message
        );
        let records = pool.records();
        let left = records
            .iter()
            .find(|record| pool.slot_path(record.slot) == path)
            .expect("skipped slot recorded");
        assert!(!left.held, "skipped slot stays free");
        host.unstick();
        let tree = rebuilt_state(&path).join("ob");
        if tree.exists() {
            fs::set_permissions(&tree, Permissions::from_mode(0o755))
                .expect("make tree writable for cleanup");
        }
    }

    #[test]
    fn reuse_skips_a_free_slot_with_a_read_only_directory_the_switch_must_change() {
        use std::os::unix::fs::PermissionsExt as _;
        dx_test_scratch::obey_permissions();
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        fs::create_dir_all(fixture.main.join(".dx")).expect("dx dir");
        commit_in(&fixture.main, ".dx/bazelrc");
        let old = ops::add(&pool, &host, &me, &from_head("feature/old")).expect("old slot");
        let _released = ops::release(&pool, &host, &me, &old.path, true).expect("release");
        let dx = state::dx_dir(&old.path);
        dx_testing::write(&dx.join("BUILD.bazel"), "left\n");
        fs::set_permissions(&dx, Permissions::from_mode(0o555)).expect("read-only");
        commit_in(&fixture.main, ".dx/BUILD.bazel");
        let other = ops::add(&pool, &host, &me, &from_head("feature/a")).expect("another slot");
        fs::set_permissions(&dx, Permissions::from_mode(0o755)).expect("writable");
        assert_ne!(other.path, old.path);
        assert_eq!(skipped(&other).len(), 1, "{:?}", other.warnings);
    }

    #[test]
    fn files_of_a_post_checkout_hook_stay_in_new_and_reused_slots() {
        use std::os::unix::fs::PermissionsExt as _;
        let fixture = Fixture::new();
        let hook = fixture.main.join(".git/hooks/post-checkout");
        dx_testing::write(&hook, "#!/bin/sh\necho made > hooked.txt\n");
        fs::set_permissions(&hook, Permissions::from_mode(0o755)).expect("executable");
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let fresh = ops::add(&pool, &host, &me, &create("feature/a")).expect("fresh");
        let made = fresh.path.join("hooked.txt");
        assert!(made.exists(), "new slot");
        let hooks_off = fixture.main.join(".git/hooks/off");
        fs::rename(&hook, &hooks_off).expect("hook off");
        fs::remove_file(&made).expect("clean slot");
        let _released = ops::release(&pool, &host, &me, &fresh.path, true).expect("release");
        fs::rename(&hooks_off, &hook).expect("hook on");
        let reused = ops::add(&pool, &host, &me, &create("feature/b")).expect("reuse");
        assert_eq!(reused.path, fresh.path);
        assert!(made.exists(), "reused slot");
    }

    #[test]
    fn a_failed_add_keeps_a_branch_that_a_hook_committed_to() {
        use std::os::unix::fs::PermissionsExt as _;
        let fixture = Fixture::new();
        ignore_user_bazelrc(&fixture);
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let old = free_slot_without_user_bazelrc(&fixture, &host, &me);
        let hook = fixture.main.join(".git/hooks/post-checkout");
        dx_testing::write(
            &hook,
            concat!(
                "#!/bin/sh\n",
                "[ \"$(git symbolic-ref -q --short HEAD)\" != feature/a ] ||\n",
                "git -c user.name=t -c user.email=t@t commit --quiet --allow-empty -m hooked\n",
            ),
        );
        fs::set_permissions(&hook, Permissions::from_mode(0o755)).expect("executable");
        let unclosed = format!("# dx: worktree slot settings begin\n{MAIN_BAZELRC}");
        fs::write(fixture.main.join("user.bazelrc"), unclosed).expect("main");

        let failed = ops::add(&pool, &host, &me, &create("feature/a")).expect_err("no copy");

        assert_eq!(failed.code, ErrorCode::IoFailed, "{failed}");
        assert_eq!(git::current_branch(&old), None);
        assert!(pool.record(2).is_none(), "the old slot was reused");
        assert_eq!(
            git_in(&fixture.main, &["log", "-1", "--format=%s", "feature/a"]).trim(),
            "hooked"
        );
    }

    #[test]
    fn reuse_keeps_a_slot_whose_include_copy_links_to_an_endless_file() {
        let fixture = Fixture::new();
        ignore_user_bazelrc(&fixture);
        fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
        let copy = first.path.join("user.bazelrc");
        fs::remove_file(&copy).expect("drop the copy");
        symlink("/dev/zero", &copy).expect("link");
        assert!(keep(&host, &pool.main, &first.path).is_some());
        let again = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
        assert_ne!(again.path, first.path);
    }

    #[test]
    fn a_slot_whose_include_sources_in_main_are_links_is_reused() {
        let fixture = Fixture::new();
        include_files(&fixture, "user.bazelrc\ntool.cfg\n");
        let dotfiles = dx_test_scratch::tempdir("dx-wt-dotfiles-");
        for (name, text) in [("user.bazelrc", MAIN_BAZELRC), ("tool.cfg", "level = 3\n")] {
            let source = dotfiles.path().join(name);
            fs::write(&source, text).expect("dotfile");
            symlink(&source, fixture.main.join(name)).expect("link");
        }
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        let _unused = ops::release(&pool, &host, &me, &first.path, true).expect("release");
        assert_eq!(keep(&host, &pool.main, &first.path), None);
        let again = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
        assert_eq!(again.path, first.path);
    }

    #[test]
    fn a_copied_user_bazelrc_keeps_the_mode_of_its_source() {
        use std::os::unix::fs::PermissionsExt as _;
        for mode in [0o600, 0o400] {
            let fixture = Fixture::new();
            ignore_user_bazelrc(&fixture);
            let source = fixture.main.join("user.bazelrc");
            fs::write(&source, MAIN_BAZELRC).expect("bazelrc");
            fs::set_permissions(&source, Permissions::from_mode(mode)).expect("mode");
            let pool = fixture.pool();
            let host = FakeHost::new();
            let me = who("s1", 10);
            let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
            let copy = added.path.join("user.bazelrc");
            let mode_of = || fs::metadata(&copy).expect("copy").permissions().mode() & 0o777;
            assert_eq!(
                fs::read_to_string(&copy).expect("copied"),
                with_slot_settings(SLOT_BAZELRC)
            );
            assert_eq!(mode_of(), mode, "new slot");
            *host.slot_rc.lock().expect("slot rc") = vec!["startup --max_idle_secs=5".to_owned()];
            let _again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("again");
            assert_eq!(mode_of(), mode, "settings written again");
        }
    }

    #[test]
    fn a_refresh_leaves_no_copy_wider_than_its_source() {
        use std::os::unix::fs::PermissionsExt as _;
        let new_setting = "startup --max_idle_secs=5";
        for (source_mode, copy_mode, changed, expected) in [
            (0o600, 0o644, false, 0o600),
            (0o600, 0o644, true, 0o600),
            (0o644, 0o600, false, 0o600),
            (0o644, 0o600, true, 0o600),
            (0o444, 0o600, false, 0o400),
            (0o444, 0o600, true, 0o400),
        ] {
            let case = format!("{source_mode:o} {copy_mode:o} changed={changed}");
            let fixture = Fixture::new();
            ignore_user_bazelrc(&fixture);
            let source = fixture.main.join("user.bazelrc");
            fs::write(&source, MAIN_BAZELRC).expect("bazelrc");
            fs::set_permissions(&source, Permissions::from_mode(source_mode)).expect("mode");
            let pool = fixture.pool();
            let host = FakeHost::new();
            let me = who("s1", 10);
            let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
            let copy = added.path.join("user.bazelrc");
            let before = fs::read_to_string(&copy).expect("copied");
            fs::set_permissions(&copy, Permissions::from_mode(copy_mode)).expect("mode");
            if changed {
                *host.slot_rc.lock().expect("slot rc") = vec![new_setting.to_owned()];
            }
            let _again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("again");
            let after = fs::read_to_string(&copy).expect("refreshed");
            assert_eq!(after != before, changed, "{case}");
            assert_eq!(after.contains(new_setting), changed, "{case}");
            assert!(after.ends_with(SLOT_BAZELRC), "{case}");
            let mode_of = || fs::metadata(&copy).expect("copy").permissions().mode() & 0o777;
            assert_eq!(mode_of(), expected, "{case}");
            let later_setting = "startup --max_idle_secs=7";
            *host.slot_rc.lock().expect("slot rc") = vec![later_setting.to_owned()];
            let _later = ops::add(&pool, &host, &me, &existing("feature/a")).expect("later");
            let later = fs::read_to_string(&copy).expect("refreshed again");
            assert!(later.contains(later_setting), "{case}");
            assert!(later.ends_with(SLOT_BAZELRC), "{case}");
            assert_eq!(mode_of(), expected, "{case} later");
        }
    }

    #[test]
    fn add_copies_user_bazelrc_only_from_a_bounded_regular_file() {
        let fixture = Fixture::new();
        ignore_user_bazelrc(&fixture);
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s1", 10);
        let source = fixture.main.join("user.bazelrc");
        symlink("/dev/zero", &source).expect("link");
        let added = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
        assert!(!added.path.join("user.bazelrc").exists());
        fs::remove_file(&source).expect("unlink");
        fs::write(&source, "#".repeat(2 << 20)).expect("large");
        let _refused = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("too large");
    }
}

fn leave_dx_state(slot: &Path) {
    let local = state::local_dir(slot);
    fs::create_dir_all(local.join("a_cache_dx_adds_later").join("digest")).expect("dx cache");
    fs::write(local.join("fingerprint"), "x").expect("old dx cache");
}

#[test]
fn bypass_add_reuses_a_free_slot_that_holds_only_state_dx_wrote() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.max_slots.store(1, Ordering::SeqCst);
    ignore_dx_local(&fixture);
    let me = Who {
        bypass: true,
        ..who("s1", 10)
    };
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    leave_dx_state(&first.path);
    let _released = ops::release(&pool, &host, &me, &first.path, false).expect("release");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    assert_eq!(second.slot, first.slot);
    assert!(
        second
            .warnings
            .iter()
            .all(|warning| warning.code != NoticeCode::Error(ErrorCode::PoolFull)),
        "{:?}",
        second.warnings
    );
    assert_eq!(pool.records().len(), 1);
}

#[test]
fn a_gone_holders_slot_with_only_dx_state_is_reclaimed() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    host.max_slots.store(1, Ordering::SeqCst);
    ignore_dx_local(&fixture);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
    leave_dx_state(&first.path);
    host.advance(ops::STOP_GRACE_SECS);
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, ops::State::Reclaimable);
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("b");
    assert_eq!(second.slot, first.slot);
    assert_eq!(pool.records().len(), 1);
}

#[test]
fn a_held_slot_stays_held_while_the_process_scan_fails() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    host.max_slots.store(1, Ordering::SeqCst);
    ignore_dx_local(&fixture);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
    leave_dx_state(&first.path);
    host.advance(ops::STOP_GRACE_SECS);
    host.blind.store(true, Ordering::SeqCst);
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, ops::State::Held);
    let full = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect_err("full");
    assert_eq!(full.code, ErrorCode::PoolFull);
    assert_eq!(
        dx_test_git::git_ok(&first.path, &first.path, &["branch", "--show-current"]),
        "feature/a"
    );
}

#[test]
fn a_held_slot_from_another_boot_is_reclaimed_though_its_pid_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.live(20);
    host.max_slots.store(1, Ordering::SeqCst);
    ignore_dx_local(&fixture);
    *host.boot.lock().expect("boot") = Some("boot-a".to_owned());
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
    leave_dx_state(&first.path);
    host.advance(ops::STOP_GRACE_SECS);
    let same_boot = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&same_boot).state, ops::State::Held);
    *host.boot.lock().expect("boot") = Some("boot-b".to_owned());
    let other_boot = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&other_boot).state, ops::State::Reclaimable);
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("b");
    assert_eq!(second.slot, first.slot);
    assert_eq!(pool.records().len(), 1);
}

#[test]
fn a_gone_holders_slot_with_user_work_is_never_reset_or_trashed() {
    fn user_entry(slot: &Path, name: &str) -> PathBuf {
        let file = state::local_dir(slot).join(name);
        fs::create_dir_all(file.parent().expect("parent")).expect("local");
        fs::write(&file, "x").expect("entry");
        file
    }
    type LeaveWork = fn(&Path) -> PathBuf;
    let cases: [(&str, LeaveWork); 3] = [
        ("fuzz", |slot| user_entry(slot, "fuzz/pkg/target/crash-1")),
        ("remote cache rc", |slot| {
            user_entry(slot, state::REMOTE_CACHE_RC)
        }),
        ("unpushed", |slot| {
            commit_in(slot, "work.txt");
            slot.join("work.txt")
        }),
    ];
    for (name, leave) in cases {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(20);
        host.max_slots.store(1, Ordering::SeqCst);
        ignore_dx_local(&fixture);
        let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
        leave_dx_state(&first.path);
        let work = leave(&first.path);
        host.advance(ops::STOP_GRACE_SECS);
        let listing = ops::list(&pool, &host, false).expect("list");
        assert_eq!(slot_one(&listing).state, ops::State::Held, "{name}");
        let full = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect_err("full");
        assert_eq!(full.code, ErrorCode::PoolFull, "{name}");
        host.max_slots.store(2, Ordering::SeqCst);
        let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("b");
        let _released =
            ops::release(&pool, &host, &who("s2", 20), &second.path, true).expect("release");
        let third = ops::add(&pool, &host, &who("s3", 20), &create("feature/c")).expect("c");
        assert_ne!(second.slot, first.slot, "{name}");
        assert_ne!(third.slot, first.slot, "{name}");
        assert!(work.exists(), "{name}");
        assert!(
            pool.record(first.slot).is_some_and(|record| record.held),
            "{name}"
        );
        assert_eq!(
            dx_test_git::git_ok(&first.path, &first.path, &["branch", "--show-current"]),
            "feature/a",
            "{name}"
        );
        let trash = state::dx_dir(&pool.base).join("trash");
        assert!(
            fs::read_dir(&trash).map_or(true, |mut entries| entries.next().is_none()),
            "{name}"
        );
    }
}

#[test]
fn a_gone_holders_stash_outlives_the_reclaim_of_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    host.max_slots.store(1, Ordering::SeqCst);
    ignore_dx_local(&fixture);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
    fs::write(first.path.join("stashed.txt"), "stashed work\n").expect("work");
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &[
            "stash",
            "push",
            "--include-untracked",
            "--message",
            "held work",
        ],
    ));
    leave_dx_state(&first.path);
    host.advance(ops::STOP_GRACE_SECS);
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("b");
    assert_eq!(second.slot, first.slot);
    let listed = dx_test_git::git_ok(&fixture.main, &fixture.main, &["stash", "list"]);
    assert!(listed.contains("held work"), "{listed}");
    let kept = dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["show", "stash@{0}^3:stashed.txt"],
    );
    assert_eq!(kept, "stashed work");
}

#[test]
fn add_trims_the_oldest_clean_free_slot_and_its_base_past_older_kept_ones() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let mut kept = Vec::new();
    for index in 0..6 {
        let added =
            ops::add(&pool, &host, &me, &create(&format!("feature/kept-{index}"))).expect("kept");
        fs::write(added.path.join("work.txt"), "work\n").expect("work");
        kept.push(added);
        host.advance(10);
    }
    let oldest_clean = ops::add(&pool, &host, &me, &create("feature/old")).expect("old");
    host.advance(10);
    let newest_clean = ops::add(&pool, &host, &me, &create("feature/new")).expect("new");
    let base = output_base(&roots, "old", &oldest_clean.path);
    for added in kept.iter().chain([&oldest_clean, &newest_clean]) {
        let _released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        host.advance(10);
    }
    host.max_slots.store(7, Ordering::SeqCst);
    let leased = ops::add(&pool, &host, &me, &create("feature/z")).expect("z");
    assert_eq!(leased.slot, newest_clean.slot);
    assert!(!oldest_clean.path.exists());
    assert!(pool.record(oldest_clean.slot).is_none());
    assert!(emptied(&base));
    for added in &kept {
        assert!(added.path.join("work.txt").exists(), "{}", added.slot);
    }
    assert_eq!(pool.records().len(), 7);
}

#[test]
fn add_deletes_a_trimmed_slot_after_it_releases_the_pool() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let old = ops::add(&pool, &host, &me, &create("feature/old")).expect("old");
    host.advance(10);
    let new = ops::add(&pool, &host, &me, &create("feature/new")).expect("new");
    let base = output_base(&roots, "old", &old.path);
    for added in [&old, &new] {
        let _released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        host.advance(10);
    }
    host.max_slots.store(1, Ordering::SeqCst);
    let mut racer = pool.clone();
    racer.lock_wait = dx_test_wait::time_left();
    let trimmed = old.path.clone();
    let (sender, receiver) = mpsc::channel();
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
        let unlinked = racer.record(old.slot).is_none() && !trimmed.exists();
        sender.send((racer.lock().is_ok(), unlinked)).expect("send");
    }));
    let leased = ops::add(&pool, &host, &me, &create("feature/z")).expect("z");
    assert_eq!(leased.slot, new.slot);
    assert_eq!(receiver.try_recv().expect("deleted"), (true, true));
    assert!(emptied(&base));
    let trash = state::dx_dir(&pool.base).join("trash");
    assert!(fs::read_dir(&trash).expect("trash").next().is_none());
}

#[test]
fn add_deletes_a_trimmed_slot_in_place_when_it_cannot_move_it_to_the_trash() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let old = ops::add(&pool, &host, &me, &create("feature/old")).expect("old");
    host.advance(10);
    let new = ops::add(&pool, &host, &me, &create("feature/new")).expect("new");
    let base = output_base(&roots, "old", &old.path);
    for added in [&old, &new] {
        let _released = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        host.advance(10);
    }
    host.max_slots.store(1, Ordering::SeqCst);
    let trash = state::dx_dir(&pool.base).join("trash");
    fs::write(&trash, "not a directory").expect("block trash");
    let leased = ops::add(&pool, &host, &me, &create("feature/z")).expect("z");
    assert_eq!(leased.slot, new.slot);
    assert!(!old.path.exists());
    assert!(pool.record(old.slot).is_none());
    assert!(emptied(&base));
    assert!(listed(&fixture.main, &old.path).is_none());
    assert!(trash.is_file());
}

#[test]
fn add_keeps_a_free_slot_with_a_running_bazel_server() {
    assert_refused(|host, slot| host.serve(70, &slot.path));
}
