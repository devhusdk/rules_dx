use crate::git;
use crate::hook;
use crate::ops::{self, State};
use crate::pool::Pool;
use core::time::Duration;
use std::fs;
use std::path::PathBuf;
use std::sync::Barrier;
use std::sync::mpsc;
use std::thread;

use super::*;

#[test]
fn add_leases_a_slot_outside_the_repo_and_checks_out_the_branch() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(added.slot, 1);
    assert!(!added.reused);
    assert_eq!(added.base.as_deref(), Some("origin/main"));
    assert!(added.path.starts_with(&fixture.cache));
    assert!(!added.path.starts_with(&fixture.main));
    assert_eq!(
        dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        "feature/a"
    );
    assert!(added.path.join("a.txt").is_file());
    let listing = ops::list(&pool, &host, false).expect("list");
    let row = listing
        .rows
        .iter()
        .find(|row| row.slot == Some(1))
        .expect("slot row");
    assert_eq!(row.state, State::Held);
    assert_eq!(row.branch.as_deref(), Some("feature/a"));
    assert_eq!(ops::path_of(&pool, "feature/a").expect("path"), added.path);
}

#[test]
fn add_leases_a_slot_in_a_submodule_checkout() {
    assert_leases_a_slot(&Fixture::submodule());
}

#[test]
fn add_leases_a_slot_in_a_separate_git_dir_clone() {
    assert_leases_a_slot(&Fixture::separate());
}

#[test]
fn same_named_repositories_opening_together_get_separate_pools() {
    let fixture = Fixture::new();
    let root = fixture.cache.parent().expect("root").to_path_buf();
    let origin = root.join("origin.git").to_string_lossy().into_owned();
    let mains: Vec<PathBuf> = ["one", "two"]
        .iter()
        .map(|side| {
            let main = root.join(side).join("shared");
            fs::create_dir_all(&main).expect("parent");
            let _unused29 = dx_test_scratch::git(
                &root,
                &root,
                &["clone", "--quiet", &origin, &main.to_string_lossy()],
            )
            .unwrap();
            fs::canonicalize(main).expect("canonical")
        })
        .collect();
    let gate = Barrier::new(mains.len());
    let bases: Vec<PathBuf> = thread::scope(|scope| {
        let handles: Vec<_> = mains
            .iter()
            .map(|main| {
                let (barrier, cache) = (&gate, &fixture.cache);
                scope.spawn(move || {
                    let _unused30 = barrier.wait();
                    Pool::open(main, cache).expect("pool opens").base
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle_value| handle_value.join().expect("join"))
            .collect()
    });
    assert_ne!(bases[0], bases[1]);
}

#[test]
fn open_refuses_a_bare_repository() {
    let fixture = Fixture::new();
    let origin = fixture.main.with_file_name("origin.git");
    let refused = Pool::open(&origin, &fixture.cache).expect_err("bare");
    assert_eq!(refused.code, "bare_repository");
    assert!(
        refused.message.contains("without --bare"),
        "{}",
        refused.message
    );
}

#[test]
fn hook_parse_refusal_names_stdin() {
    let refused = hook::parse("").expect_err("empty");
    assert_eq!(refused.code, "bad_hook_input");
    assert!(refused.message.contains("on stdin"), "{}", refused.message);
}

#[test]
fn hook_event_names_are_stable() {
    let events = hook::Kind::ALL.map(hook::Kind::event);
    assert_eq!(
        events,
        [
            Some("WorktreeCreate"),
            Some("WorktreeRemove"),
            Some("SubagentStop"),
            Some("PreToolUse"),
            None
        ]
    );
}

#[test]
fn open_refuses_a_linked_worktree_of_a_bare_repository() {
    let fixture = Fixture::new();
    let origin = fixture.main.with_file_name("origin.git");
    let linked = fixture.main.with_file_name("bare-linked");
    let _unused31 = dx_test_scratch::git(
        &origin,
        &origin,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "feature/bare",
            &linked.to_string_lossy(),
            "main",
        ],
    )
    .unwrap();
    let refused = Pool::open(&linked, &fixture.cache).expect_err("bare linked");
    assert_eq!(refused.code, "bare_repository");
    assert!(
        refused.message.contains("without --bare"),
        "{}",
        refused.message
    );
}

#[test]
fn open_refuses_a_directory_outside_git() {
    let outside = dx_test_scratch::scratch("dx-worktree-open-").expect("tempdir");
    let cache = outside.path().join("cache");
    let refused = Pool::open(outside.path(), &cache).expect_err("not a repo");
    assert_eq!(refused.code, "not_a_repository");
    assert!(refused.usage);
    assert!(
        refused
            .message
            .contains("run dx worktree from a git checkout"),
        "{}",
        refused.message
    );
}

#[test]
fn parse_checkouts_marks_bare_entries() {
    let found = git::parse_checkouts(
        "worktree /r/origin.git\nbare\n\nworktree /r/slot\nHEAD abc\nbranch refs/heads/a\n",
    );
    assert_eq!(found.len(), 2);
    assert!(found[0].bare);
    assert!(!found[1].bare);
    assert_eq!(found[1].branch.as_deref(), Some("a"));
}

#[test]
fn open_slot_finds_the_pool_of_a_deleted_slot_directory() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    fs::remove_dir_all(&added.path).expect("remove slot");
    let found = Pool::open_slot(&added.path).expect("pool found");
    let _unused38 =
        ops::release(&found, &host, &who("s2", 20), &added.path, true).expect("force release");
    assert!(pool.record(added.slot).is_none());
}

#[test]
fn open_slot_needs_no_git_only_the_marker_and_the_main_checkout() {
    let (_scratch, gone) = marker_pool(Some("\n"), true);
    assert!(Pool::open_slot(&gone).is_some());
}

#[test]
fn open_slot_accepts_a_crlf_marker() {
    let (_scratch, gone) = marker_pool(Some("\r\n"), true);
    assert!(Pool::open_slot(&gone).is_some());
}

#[test]
fn open_slot_refuses_a_missing_marker() {
    let (_scratch, gone) = marker_pool(None, true);
    assert!(Pool::open_slot(&gone).is_none());
}

#[test]
fn open_slot_refuses_a_marker_whose_main_checkout_is_gone() {
    let (_scratch, gone) = marker_pool(Some("\n"), false);
    assert!(Pool::open_slot(&gone).is_none());
}

#[test]
fn open_slot_refuses_a_relative_marker() {
    let (_scratch, gone) = marker_pool(Some(".\n"), true);
    assert!(Pool::open_slot(&gone).is_none());
}

#[test]
fn pool_find_creates_nothing() {
    let fixture = Fixture::new();
    assert!(Pool::find(&fixture.main, &fixture.cache).is_none());
    assert!(!fixture.cache.exists());
    let pool = fixture.pool();
    let found = Pool::find(&fixture.main, &fixture.cache).expect("existing pool");
    assert_eq!(found.base, pool.base);
}

#[test]
fn the_lease_is_found_from_a_path_inside_the_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let inner = added.path.join("sub").join("dir");
    fs::create_dir_all(&inner).expect("dirs");
    let (slot_path, record) = crate::pool::lease_for_workspace(&inner).expect("lease");
    assert_eq!(slot_path, added.path);
    assert_eq!(record.session.as_deref(), Some("s1"));
    assert!(record.held);
    assert!(crate::pool::lease_for_workspace(&fixture.main).is_none());
}

#[test]
fn only_canonical_slot_numbers_name_a_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let base = added.path.parent().expect("base").to_path_buf();
    for name in ["01", "+1"] {
        let alias = base.join(name);
        fs::create_dir_all(&alias).expect("alias");
        assert_eq!(pool.slot_of(&alias), None, "{name}");
        assert!(crate::pool::lease_for_workspace(&alias).is_none(), "{name}");
    }
}

#[test]
fn git_run_until_reports_a_stop_and_otherwise_matches_run() {
    let fixture = Fixture::new();
    let long = Duration::from_secs(60);
    let args = ["rev-parse", "HEAD"];
    let stopped = git::run_until(&fixture.main, &args, long, &|| Some(15i32)).expect_err("stopped");
    assert_eq!(stopped.signal, Some(15i32));
    let read = git::run_until(&fixture.main, &args, long, &|| None).expect("read");
    assert_eq!(read, git::run(&fixture.main, &args).expect("run"));
}

#[test]
fn git_run_with_input_handles_stdin_larger_than_a_pipe_buffer() {
    let fixture = Fixture::new();
    let mut input = Vec::new();
    for index in 0..6000u32 {
        input.extend_from_slice(format!("deps/{index:0>60}\0").as_bytes());
    }
    let (sender, receiver) = mpsc::channel();
    let main = fixture.main;
    let _unused239 = thread::spawn(move || {
        let args = ["check-ignore", "-z", "--stdin"];
        drop(sender.send(git::run_with_input(&main, &args, &input)));
    });
    let result = receiver
        .recv_timeout(Duration::from_secs(60))
        .expect("git did not hang");
    let _output = result.expect("git succeeds");
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn git_run_removes_a_worktree_whose_dir_name_is_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    let fixture = Fixture::new();
    let dir = fixture.main.join(OsStr::from_bytes(b"wt-\xff"));
    let add = [
        OsStr::new("worktree"),
        OsStr::new("add"),
        OsStr::new("--detach"),
        OsStr::new("--quiet"),
        dir.as_os_str(),
    ];
    let _unused240 = git::run(&fixture.main, &add).expect("add");
    let remove = [
        OsStr::new("worktree"),
        OsStr::new("remove"),
        OsStr::new("--force"),
        dir.as_os_str(),
    ];
    let _unused241 = git::run(&fixture.main, &remove).expect("remove");
    assert!(!dir.exists());
}

#[test]
fn current_branch_reads_head_without_starting_git() {
    let scratch = dx_test_scratch::scratch("dx-worktree-open-").expect("tempdir");
    let gitdir = scratch.path().join("meta");
    fs::create_dir_all(&gitdir).expect("gitdir");
    let checkout = scratch.path().join("slot");
    fs::create_dir_all(&checkout).expect("checkout");
    fs::write(checkout.join(".git"), "gitdir: ../meta\n").expect("pointer");
    fs::write(gitdir.join("HEAD"), "ref: refs/heads/feature/a\n").expect("head");
    assert_eq!(git::current_branch(&checkout).as_deref(), Some("feature/a"));
    fs::write(gitdir.join("HEAD"), format!("{}\n", "a".repeat(40))).expect("detach");
    assert_eq!(git::current_branch(&checkout), None);
}
