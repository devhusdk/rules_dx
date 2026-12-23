use crate::ops::{self, State, Warning};
use crate::pool::{self, Pool};
use crate::{bazelisk, git, setup, written};
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_path::state;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

const BROKEN: [(&str, Work); 3] = [
    ("cut off", |file| {
        let text = fs::read_to_string(file).expect("record");
        fs::write(file, text.get(..20).expect("start")).expect("cut");
    }),
    ("without a flag that every record carries", |file| {
        let text = fs::read_to_string(file).expect("record");
        let mut record: serde_json::Value = serde_json::from_str(&text).expect("json");
        let _flag = record
            .as_object_mut()
            .expect("object")
            .remove("broken")
            .expect("flag");
        fs::write(file, record.to_string()).expect("older");
    }),
    ("of another slot", |file| {
        let text = fs::read_to_string(file).expect("record");
        let mut record: serde_json::Value = serde_json::from_str(&text).expect("json");
        record["slot"] = 9u32.into();
        fs::write(file, record.to_string()).expect("other");
    }),
];

struct Unreadable {
    bytes: Vec<u8>,
    file: PathBuf,
    path: PathBuf,
    slot: u32,
}

impl Unreadable {
    fn free(pool: &Pool, host: &FakeHost, spoil: Work) -> Self {
        let me = who("s1", 10);
        let added = ops::add(pool, host, &me, &create("feature/a")).expect("add");
        let _released = ops::release(pool, host, &me, &added.path, false).expect("release");
        let file = pool.record_path(added.slot);
        spoil(&file);
        Self {
            bytes: fs::read(&file).expect("bytes"),
            file,
            path: added.path,
            slot: added.slot,
        }
    }

    fn is_named_in(&self, message: &str) -> bool {
        message.contains(&self.file.display().to_string())
            && message.contains(&format!(
                "`dx worktree release --force {}`",
                self.path.display()
            ))
    }

    fn is_warned_about(&self, warnings: &[Warning]) -> bool {
        warnings.iter().any(|warning| {
            warning.code == NoticeCode::Error(ErrorCode::RecordUnreadable)
                && self.is_named_in(&warning.message)
        })
    }

    fn assert_untouched(&self, name: &str) {
        assert_eq!(fs::read(&self.file).expect("record"), self.bytes, "{name}");
        assert_eq!(
            fs::read_to_string(self.path.join("a.txt")).expect("checkout"),
            "one\n",
            "{name}"
        );
    }
}

#[test]
fn a_slot_whose_record_cannot_be_read_is_in_use_for_every_command_and_named_by_each() {
    for (name, spoil) in BROKEN {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s2", 20);
        host.live(20);
        let slot = Unreadable::free(&pool, &host, spoil);
        host.advance(31 * DAY);

        let listing = ops::list(&pool, &host, true).expect("list");
        let row = slot_one(&listing);
        assert_eq!(row.state, State::Held, "{name}");
        assert_eq!(row.reason, Some("record unreadable"), "{name}");
        assert!(!row.prunable, "{name}");
        assert!(slot.is_warned_about(&listing.warnings), "{name}");

        let added = ops::add(&pool, &host, &me, &create("feature/b")).expect("add");
        assert_ne!(added.slot, slot.slot, "{name}");
        assert!(slot.is_warned_about(&added.warnings), "{name}");
        let again = ops::add(&pool, &host, &me, &existing("feature/b")).expect("add again");
        assert_eq!(again.slot, added.slot, "{name}");
        assert!(slot.is_warned_about(&again.warnings), "{name}");

        for apply in [false, true] {
            let pruned = ops::prune(&pool, &host, apply, true, None).expect("prune");
            assert!(
                pruned
                    .plan
                    .slots
                    .iter()
                    .all(|found| found.slot != slot.slot),
                "{name}"
            );
            assert!(slot.is_warned_about(&pruned.warnings), "{name}");
        }

        host.max_slots.store(2, Ordering::SeqCst);
        let full = ops::add(&pool, &host, &me, &create("feature/c")).expect_err("full");
        assert_eq!(full.code, ErrorCode::PoolFull, "{name}");
        assert!(slot.is_named_in(&full.message), "{name}: {}", full.message);

        let refused = ops::release(&pool, &host, &me, &slot.path, false).expect_err("unreadable");
        assert_eq!(refused.code, ErrorCode::RecordUnreadable, "{name}");
        assert!(slot.is_named_in(&refused.message), "{name}");
        slot.assert_untouched(name);
    }
}

#[test]
fn a_forced_release_makes_a_slot_with_an_unreadable_record_usable_again() {
    for (name, spoil) in BROKEN {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s2", 20);
        host.live(20);
        let slot = Unreadable::free(&pool, &host, spoil);
        let released = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
        assert!(!released.already_free, "{name}");
        assert!(!pool.record(slot.slot).expect(name).held, "{name}");
        let added = ops::add(&pool, &host, &me, &create("feature/b")).expect("add");
        assert_eq!(added.slot, slot.slot, "{name}");
        assert!(added.warnings.is_empty(), "{name}: {:?}", added.warnings);
    }
}

#[test]
fn the_number_of_a_missing_slot_stays_taken_while_its_record_cannot_be_read() {
    for (name, spoil) in BROKEN {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s2", 20);
        let slot = Unreadable::free(&pool, &host, spoil);
        fs::remove_dir_all(&slot.path).expect("remove slot");

        let listing = ops::list(&pool, &host, false).expect("list");
        assert_eq!(slot_one(&listing).state, State::Held, "{name}");
        let added = ops::add(&pool, &host, &me, &create("feature/b")).expect("add");
        assert_ne!(added.slot, slot.slot, "{name}");
        assert_eq!(fs::read(&slot.file).expect("record"), slot.bytes, "{name}");

        let released = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
        assert!(released.already_free, "{name}");
        assert!(!slot.file.exists(), "{name}");
    }
}

#[test]
fn a_directory_that_is_no_checkout_and_has_an_unreadable_record_is_never_released() {
    for (name, listed_by_git) in [("listed by git", true), ("forgotten by git", false)] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        let me = who("s2", 20);
        let slot = Unreadable::free(&pool, &host, BROKEN[0].1);
        block(&host, &slot.path, Blocker::NoGit);
        if !listed_by_git {
            let path = slot.path.to_str().expect("utf8");
            drop(git_in(&pool.main, &["worktree", "unlock", path]));
            drop(git_in(&pool.main, &["worktree", "prune"]));
        }
        assert_eq!(
            listed(&pool.main, &slot.path).is_some(),
            listed_by_git,
            "{name}"
        );

        let refused = ops::release(&pool, &host, &me, &slot.path, true).expect_err("no checkout");
        assert_eq!(refused.code, ErrorCode::RecordUnreadable, "{name}");
        assert!(
            refused.message.contains("is no git checkout"),
            "{name}: {}",
            refused.message
        );
        slot.assert_untouched(name);

        fs::remove_dir_all(&slot.path).expect("follow the advice");
        let _released = ops::release(&pool, &host, &me, &slot.path, true).expect("forced");
        assert!(!slot.file.exists(), "{name}");
        assert!(listed(&pool.main, &slot.path).is_none(), "{name}");
    }
}

#[test]
fn other_files_beside_the_records_are_not_taken_for_records() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let records = state::dx_dir(&pool.base);
    for name in ["01.json", "notes.json", "2.json.tmp"] {
        fs::write(records.join(name), "x").expect("other file");
    }
    let listing = ops::list(&pool, &host, false).expect("list");
    assert!(listing.warnings.is_empty(), "{:?}", listing.warnings);
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_naming_it_and_not_an_absent_file() {
    type Read = fn(&Fixture, &Path) -> (PathBuf, Box<dyn Fn() -> Option<String>>);
    let cases: [(&str, Read); 5] = [
        ("pool marker", |fixture, _slot| {
            let (main, cache) = (fixture.pool().main, fixture.cache.clone());
            let marker = state::dx_dir(&fixture.pool().base).join("repo");
            let open = move || {
                Pool::open(&main, &cache)
                    .err()
                    .map(|error| error.to_string())
            };
            (marker, Box::new(open))
        }),
        ("lease record", |fixture, slot| {
            let dir = slot.to_path_buf();
            let hold = move || {
                pool::hold_busy(&dir, Duration::ZERO)?
                    .err()
                    .map(|error| error.to_string())
            };
            (fixture.pool().record_path(1), Box::new(hold))
        }),
        ("list of copies", |_fixture, slot| {
            let dir = slot.to_path_buf();
            let copies = git::admin_dir(slot).expect("admin").join("dx-copies");
            let remember = move || {
                written::remember(&dir, &[(".env", "a".repeat(64))])
                    .err()
                    .map(|error| error.to_string())
            };
            (copies, Box::new(remember))
        }),
        ("hooks file", |_fixture, slot| {
            let dir = slot.to_path_buf();
            let missing = move || {
                setup::workspace_missing(&dir)
                    .1
                    .first()
                    .map(ToString::to_string)
            };
            (slot.join(setup::SETTINGS), Box::new(missing))
        }),
        ("Bazelisk download", |fixture, _slot| {
            let home = fixture.cache.join("bazelisk");
            let named = home.join("downloads/metadata/bazelbuild/bazel-9.0.0-linux-x86_64");
            let unpinned = move || {
                bazelisk::unpinned(&home, &[], 0)
                    .err()
                    .map(|error| error.to_string())
            };
            (named, Box::new(unpinned))
        }),
    ];
    for (name, read) in cases {
        let fixture = Fixture::new();
        let host = FakeHost::new();
        let added =
            ops::add(&fixture.pool(), &host, &who("s1", 10), &create("feature/a")).expect("add");
        let (file, failure) = read(&fixture, &added.path);
        assert_eq!(failure(), None, "{name}");
        dx_atomic_fs::discard_file(&file);
        fs::create_dir_all(&file).expect("a directory in its place");
        let message = failure().expect(name);
        assert!(
            message.contains(&file.display().to_string()),
            "{name}: {message}"
        );
        assert!(file.is_dir(), "{name}");
    }
}

#[test]
fn a_free_slot_with_an_unreadable_list_of_copies_never_stops_add() {
    let cases: [(&str, Work, bool); 2] = [
        (
            "not UTF-8",
            |file| fs::write(file, b"\xff").expect("spoil"),
            true,
        ),
        (
            "a directory",
            |file| {
                fs::remove_file(file).expect("remove");
                fs::create_dir_all(file).expect("directory");
            },
            false,
        ),
    ];
    for (name, spoil, reused) in cases {
        let fixture = Fixture::new();
        include_files(&fixture, ".env\n");
        fs::write(fixture.main.join(".env"), "A=1\n").expect("env");
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(10);
        let me = who("s1", 10);
        let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("add a");
        let list = git::admin_dir(&first.path)
            .expect("admin")
            .join("dx-copies");
        let _released = ops::release(&pool, &host, &me, &first.path, true).expect("release a");
        spoil(&list);
        for branch in ["feature/b", "feature/c"] {
            host.advance(10);
            let added = ops::add(&pool, &host, &me, &create(branch)).expect(name);
            assert_eq!(added.slot == first.slot, reused, "{name}: {branch}");
            assert_eq!(
                fs::read_to_string(added.path.join(".env")).expect("copied"),
                "A=1\n",
                "{name}: {branch}"
            );
            let copies = written::copies(&added.path).expect("a readable list");
            assert!(copies.contains_key(".env"), "{name}: {branch}");
            let named = added.warnings.iter().any(|warning| {
                warning.code == NoticeCode::SlotSkipped
                    && warning.message.contains(&list.display().to_string())
            });
            assert_eq!(named, !reused, "{name}: {branch}: {:?}", added.warnings);
            if reused {
                let _again =
                    ops::release(&pool, &host, &me, &added.path, true).expect("release again");
            }
        }
    }
}
