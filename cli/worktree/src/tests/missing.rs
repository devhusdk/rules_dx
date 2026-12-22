use crate::ops::{self, Added};
use crate::pool::Pool;
use dx_error::code::ErrorCode;
use std::fs;

use super::*;

type Command = fn(&Pool, &FakeHost);

const NO_WORK: (&str, Work) = ("nothing", |_| {});

const WORK: [(&str, Work); 3] = [
    ("a staged file", |slot| {
        fs::write(slot.join("wip.txt"), "x").expect("wip");
        drop(git_in(slot, &["add", "wip.txt"]));
    }),
    ("a commit on a detached HEAD", |slot| {
        drop(git_in(slot, &["switch", "--quiet", "--detach"]));
        commit_in(slot, "mine.txt");
    }),
    ("a bisect", |slot| {
        drop(git_in(slot, &["bisect", "start"]));
    }),
];

const READS: [(&str, Command); 3] = [
    ("list", |pool, host| {
        drop(ops::list(pool, host, true).expect("list"));
    }),
    ("path", |pool, _host| {
        let missing = ops::path_of(pool, "feature/0").expect_err("no path");
        assert_eq!(missing.code, ErrorCode::BranchNotHeld);
    }),
    ("prune without --apply", |pool, host| {
        drop(ops::prune(pool, host, false, false, None).expect("prune"));
    }),
];

const CHANGES: [(&str, Command); 2] = [
    ("add", |pool, host| {
        let added = ops::add(pool, host, &who("s2", 20), &create("feature/new")).expect("add");
        assert!(added.path.join(".git").exists());
    }),
    ("prune --apply", |pool, host| {
        drop(ops::prune(pool, host, true, false, None).expect("prune"));
    }),
];

fn slot_with(pool: &Pool, host: &FakeHost, number: usize, work: Work) -> Added {
    let branch = format!("feature/{number}");
    let slot = ops::add(pool, host, &who("s1", 10), &create(&branch)).expect("add");
    work(&slot.path);
    slot
}

fn state(slot: &Added) -> [String; 3] {
    [
        &["rev-parse", "HEAD"][..],
        &["status", "--porcelain", "--branch"],
        &["diff", "--cached", "--name-only"],
    ]
    .map(|args| git_in(&slot.path, args))
}

fn known(pool: &Pool, slot: &Added) -> (bool, bool) {
    (
        pool.record(slot.slot).is_some(),
        listed(&pool.main, &slot.path).is_some(),
    )
}

#[test]
fn a_pool_that_is_moved_away_and_back_keeps_the_work_of_every_slot() {
    for (name, run) in READS.into_iter().chain(CHANGES) {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let slots: Vec<Added> = WORK
            .into_iter()
            .chain([NO_WORK])
            .enumerate()
            .map(|(number, (_, work))| slot_with(&pool, &host, number, work))
            .collect();
        let before: Vec<_> = slots.iter().map(state).collect();
        let away = pool.base.with_file_name("away");
        fs::rename(&pool.base, &away).expect("move the pool away");
        host.advance(31 * DAY);

        run(&fixture.pool(), &host);

        for slot in &slots {
            assert!(!slot.path.exists(), "{name}: slot {} is taken", slot.slot);
        }
        fs::remove_dir_all(&pool.base).expect("remove the new pool");
        fs::rename(&away, &pool.base).expect("move the pool back");
        assert_eq!(
            slots.iter().map(state).collect::<Vec<_>>(),
            before,
            "{name}"
        );
        for slot in &slots {
            assert_eq!(known(&pool, slot), (true, true), "{name}");
        }
    }
}

#[test]
fn a_command_that_only_reads_forgets_no_slot() {
    for (work_name, work) in WORK.into_iter().chain([NO_WORK]) {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let slot = slot_with(&pool, &host, 0, work);
        fs::remove_dir_all(&slot.path).expect("delete slot");
        for (name, run) in READS {
            run(&pool, &host);
            assert_eq!(known(&pool, &slot), (true, true), "{name}, {work_name}");
        }
        let listing = ops::list(&pool, &host, false).expect("list");
        let row = listing
            .rows
            .iter()
            .find(|row| row.slot == Some(slot.slot))
            .expect("row");
        assert_eq!(row.reason, Some("missing"), "{work_name}");
    }
}

#[test]
fn a_slot_whose_directory_is_missing_is_forgotten_only_when_git_holds_no_work_of_it() {
    for (name, run) in CHANGES {
        for (work_name, work) in WORK {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            let slot = slot_with(&pool, &host, 0, work);
            let before = state(&slot);
            let away = pool.base.with_file_name("away");
            fs::rename(&slot.path, &away).expect("move the slot away");
            host.advance(31 * DAY);
            run(&pool, &host);
            assert_eq!(known(&pool, &slot), (true, true), "{name}, {work_name}");
            fs::rename(&away, &slot.path).expect("move the slot back");
            assert_eq!(state(&slot), before, "{name}, {work_name}");
        }
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let slot = slot_with(&pool, &host, 0, NO_WORK.1);
        fs::remove_dir_all(&slot.path).expect("delete slot");
        run(&pool, &host);
        let branch = listed(&pool.main, &slot.path).and_then(|found| found.branch);
        assert_ne!(branch.as_deref(), Some("feature/0"), "{name}");
    }
}

#[test]
fn release_gives_up_the_work_of_a_missing_slot_only_with_force() {
    for with_record in [true, false] {
        for (name, work) in WORK {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = FakeHost::new();
            let me = who("s1", 10);
            let slot = slot_with(&pool, &host, 0, work);
            fs::remove_dir_all(&slot.path).expect("delete slot");
            if !with_record {
                pool.remove(slot.slot);
            }
            let refused =
                ops::release(&pool, &host, &me, &slot.path, false).expect_err("holds work");
            assert_eq!(refused.code, ErrorCode::NotACheckout, "{name}");
            assert_eq!(known(&pool, &slot), (with_record, true), "{name}");

            let released = ops::release(&pool, &host, &me, &slot.path, true).expect("force");
            assert!(released.already_free, "{name}");
            assert_eq!(known(&pool, &slot), (false, false), "{name}");
        }
    }
}

#[test]
fn add_names_the_missing_slot_that_has_the_branch_and_how_to_give_it_up() {
    for (moved, request) in [
        ("slot", existing("feature/0")),
        ("slot", forced("feature/0")),
        ("pool", existing("feature/0")),
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let slot = slot_with(&pool, &host, 0, WORK[0].1);
        let gone = if moved == "slot" {
            &slot.path
        } else {
            &pool.base
        };
        fs::remove_dir_all(gone).expect("delete");
        let opened = fixture.pool();
        let me = who("s1", 10);
        let refused = ops::add(&opened, &host, &me, &request).expect_err("branch is held");
        assert_eq!(refused.code, ErrorCode::BranchHeld, "{moved}");
        assert!(
            refused.message.contains("`dx worktree release --force "),
            "{}",
            refused.message
        );

        let _released = ops::release(&opened, &host, &me, &slot.path, true).expect("release");
        let added = ops::add(&opened, &host, &me, &existing("feature/0")).expect("add");
        assert_eq!(added.slot, slot.slot, "{moved}");
    }
}
