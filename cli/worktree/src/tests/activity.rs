#[cfg(target_os = "macos")]
use crate::host::Host as _;
use crate::ops::{self, State};
use core::sync::atomic::Ordering;
use std::fs;
use std::path::PathBuf;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process;

use super::*;

#[test]
fn add_warns_when_the_holder_pid_is_gone() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.warnings.len(), 1, "{:?}", added.warnings);
    assert_eq!(added.warnings[0].code, "holder_gone");
    assert_eq!(pool.records()[0].pid, Some(10));
    assert!(pool.records()[0].held);
}

#[test]
fn re_adding_a_held_branch_renews_a_dead_holder_pid() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.kill(10);
    host.advance(ops::STOP_GRACE_SECS);
    host.live(11);
    let again = ops::add(&pool, &host, &who("s1", 11), &existing("feature/a")).expect("re-add");
    assert!(again.reused);
    assert_eq!(again.warnings.len(), 1, "{:?}", again.warnings);
    assert_eq!(again.warnings[0].code, "holder_renewed");
    let record = pool
        .records()
        .into_iter()
        .find(|reader| reader.slot == first.slot)
        .expect("record");
    assert_eq!(record.pid, Some(11));
    host.live(20);
    let other = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("add b");
    assert_ne!(other.slot, first.slot);
}

#[test]
fn re_adding_does_not_renew_a_live_holder() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.live(11);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let again = ops::add(&pool, &host, &who("s1", 11), &existing("feature/a")).expect("re-add");
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    let record = pool
        .records()
        .into_iter()
        .find(|reader| reader.slot == first.slot)
        .expect("record");
    assert_eq!(record.pid, Some(10));
}

#[test]
fn add_keeps_a_free_slot_with_a_process_in_it() {
    assert_refused(|host, slot| host.occupy(&slot.path));
}

#[test]
fn add_keeps_a_free_slot_with_a_busy_lock() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let slots = three_free_slots(&pool, &host, &me);
    let _busy = pool.try_quiet(slots[0].slot).expect("quiet").expect("free");
    let (kept, gone) = gone_after_add(&pool, &host, &me, &slots);
    assert_ne!(kept, slots[0].slot);
    assert!(!gone.contains(&slots[0].slot), "{gone:?}");
    assert!(slots[0].path.exists());
    assert!(pool.record(slots[0].slot).is_some());
    assert_eq!(gone.len(), 1, "{gone:?}");
}

#[test]
fn a_slot_with_a_running_dx_command_lists_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let _unused76 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let idle = ops::list(&pool, &host, false).expect("list");
    assert!(!slot_one(&idle).busy);
    let _running = run_dx_in(&pool, 1);
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(slot_one(&listing).busy);
}

#[test]
fn a_slot_whose_busy_file_cannot_be_opened_lists_as_busy() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let _unused77 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    dx_atomic_fs::discard_file(pool.busy_path(1));
    fs::create_dir_all(pool.busy_path(1)).expect("busy file that cannot be opened");
    assert!(pool.busy(1));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(slot_one(&listing).busy);
}

#[test]
fn add_skips_a_free_slot_with_a_running_dx_command() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused79 = ops::release(&pool, &host, &me, &first.path, false).expect("release");
    let running = run_dx_in(&pool, 1);
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
    drop(running);
    let third = ops::add(&pool, &host, &me, &create("feature/c")).expect("third");
    assert_eq!(third.slot, 1);
}

#[test]
fn a_dead_holder_with_a_dirty_tree_keeps_its_slot() {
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
    fs::write(first.path.join("a.txt"), "dirty\n").expect("dirty");
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert!(
        slot_one(&listing)
            .reason
            .is_some_and(|reason| reason.contains("uncommitted"))
    );
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    assert!(
        refused.message.contains("uncommitted"),
        "{}",
        refused.message
    );
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
}

#[test]
fn a_dead_holder_with_unpushed_commits_keeps_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    fs::write(first.path.join("a.txt"), "work\n").expect("write");
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["add", "a.txt"],
    ));
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["commit", "--quiet", "-m", "work"],
    ));
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert!(
        slot_one(&listing)
            .reason
            .is_some_and(|reason| reason.contains("not pushed"))
    );
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
}

#[test]
fn a_dead_holder_with_unpushed_commits_and_a_dirty_tree_reports_the_dirty_tree() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    fs::write(first.path.join("a.txt"), "work\n").expect("write");
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["add", "a.txt"],
    ));
    drop(dx_test_git::git_ok(
        &first.path,
        &first.path,
        &["commit", "--quiet", "-m", "work"],
    ));
    fs::write(first.path.join("a.txt"), "dirty\n").expect("dirty");
    let listing = ops::list(&pool, &host, false).expect("list");
    assert_eq!(slot_one(&listing).state, State::Held);
    assert_eq!(
        slot_one(&listing).reason,
        Some("holder gone, tree has uncommitted changes")
    );
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    assert!(
        refused
            .message
            .contains("; holder gone, tree has uncommitted changes;"),
        "{}",
        refused.message
    );
    assert!(
        !refused.message.contains("not pushed"),
        "{}",
        refused.message
    );
}

#[test]
fn a_live_holder_keeps_its_slot_after_a_day() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let _unused85 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(3 * DAY);
    let second = ops::add(&pool, &host, &who("s2", 20), &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
}

#[test]
fn without_a_process_list_stop_server_still_shuts_down_and_reports_failure() {
    let host = FakeHost::new();
    host.ps_missing.store(true, Ordering::SeqCst);
    let path = PathBuf::from("/work/slot");
    assert!(!ops::stop_server(&host, &path));
    assert_eq!(host.shutdown_paths(), vec![path.clone()]);
    host.shutdown_fails.store(true, Ordering::SeqCst);
    assert!(ops::stop_server(&host, &path));
}

#[test]
fn a_long_dx_command_counts_as_activity_until_it_ends() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, _base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    host.kill(10);
    let held = run_dx_at(&pool, &host, &path);
    host.advance(ops::RELEASE_IDLE_SECS * 2);
    finish_dx_at(&host, held);
    host.advance(60);
    let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
    assert_eq!(released_paths(&pruned), Vec::<PathBuf>::new());
    assert!(slot_held(&pool, &path));
}

#[test]
fn add_skips_a_free_slot_with_a_process_in_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    let _unused = ops::release(&pool, &host, &me, &first.path, false).expect("release");
    host.occupy(&first.path.join("src"));
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("second");
    assert_eq!(second.slot, 2);
    assert!(!slot_held(&pool, &first.path));
    host.vacate();
    let third = ops::add(&pool, &host, &me, &create("feature/c")).expect("third");
    assert_eq!(third.slot, first.slot);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_process_holding_a_file_open_in_a_slot_is_found() {
    use process::{Command, Stdio};
    use std::io::{BufRead as _, BufReader};
    let slot = dx_test_scratch::tempdir("dx-worktree-activity-");
    let elsewhere = dx_test_scratch::tempdir("dx-worktree-activity-");
    #[cfg(target_os = "linux")]
    let scan = || scan_own_namespace(process::id());
    #[cfg(target_os = "macos")]
    let scan = || crate::host::SYSTEM.processes();
    assert_ne!(scan().inside(slot.path()), Some(true));
    let mut child = dx_test_scratch::KillOnDrop::new(
        Command::new("sh")
            .arg("-c")
            .arg("exec 3>\"$1\"; echo open; exec sleep 60")
            .arg("sh")
            .arg(slot.path().join("out.log"))
            .current_dir(elsewhere.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn"),
    );
    let mut line = String::new();
    let _read = BufReader::new(child.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("ready");
    assert_eq!(line, "open\n");
    let found = scan().inside(slot.path());
    child.stop().expect("stop");
    assert_eq!(found, Some(true));
    assert_ne!(scan().inside(slot.path()), Some(true));
}

#[test]
fn a_doubtful_scan_never_reuses_a_slot_with_work_in_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let second = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    for added in [&first, &second] {
        let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
    }
    fs::write(first.path.join("wip.txt"), "x").expect("wip");
    host.doubtful.store(true, Ordering::SeqCst);
    let again = ops::add(&pool, &host, &me, &existing("feature/a")).expect("a again");
    assert_eq!(again.path, second.path);
    assert!(first.path.join("wip.txt").exists());
    let _unused = ops::release(&pool, &host, &me, &again.path, true).expect("release");
    fs::write(second.path.join("notes.txt"), "y").expect("notes");
    host.max_slots.store(2, Ordering::SeqCst);
    let full = ops::add(&pool, &host, &me, &existing("feature/b")).expect_err("full");
    assert_eq!(full.code, "pool_full");
    assert!(first.path.join("wip.txt").exists());
    assert!(second.path.join("notes.txt").exists());
}

#[test]
fn a_doubtful_scan_reuses_only_a_slot_whose_ignored_files_are_disposable() {
    let fixture = Fixture::new();
    include_user_bazelrc(&fixture);
    fs::write(fixture.main.join("user.bazelrc"), MAIN_BAZELRC).expect("bazelrc");
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let added: Vec<PathBuf> = ["feature/a", "feature/b", "feature/c"]
        .into_iter()
        .map(|name| {
            ops::add(&pool, &host, &me, &create(name))
                .expect("add")
                .path
        })
        .collect();
    for path in &added {
        let _unused = ops::release(&pool, &host, &me, path, true).expect("release");
    }
    fs::write(added[0].join("local.txt"), "x").expect("local");
    drop(dx_test_git::git_ok(
        &added[0],
        &added[0],
        &["add", "local.txt"],
    ));
    drop(dx_test_git::git_ok(
        &added[0],
        &added[0],
        &["commit", "--quiet", "-m", "local only"],
    ));
    let common = fixture.main.join(".git").join("info");
    fs::create_dir_all(&common).expect("info");
    fs::write(common.join("exclude"), "scratch.log\n").expect("exclude");
    fs::write(added[1].join("scratch.log"), "y").expect("ignored");
    host.doubtful.store(true, Ordering::SeqCst);
    let again = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(again.path, added[2]);
    assert!(added[0].join("local.txt").exists());
    assert!(added[1].join("scratch.log").exists());
}

#[test]
fn add_scans_the_processes_once() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    for name in ["feature/a", "feature/b", "feature/c"] {
        let added = ops::add(&pool, &host, &me, &create(name)).expect("add");
        let _unused = ops::release(&pool, &host, &me, &added.path, true).expect("release");
        host.occupy(&added.path);
    }
    host.scans.store(0, Ordering::SeqCst);
    let added = ops::add(&pool, &host, &me, &create("feature/d")).expect("d");
    assert_eq!(added.slot, 4);
    assert_eq!(host.scans.load(Ordering::SeqCst), 1);
}
