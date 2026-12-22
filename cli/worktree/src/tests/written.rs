use super::support::*;
use crate::git;
use crate::ops;
use crate::pool::Pool;
use dx_error::code::ErrorCode;
use dx_path::state;
use dx_tree_digest::digest_table;
use std::fs;
use std::path::{Path, PathBuf};

const COMMON: &str = "common --config=mine\n";
const HEAP: &str = "startup --host_jvm_args=-XX:MinHeapFreeRatio=10";

type Arrange = fn(&Slot);

struct Slot {
    fixture: Fixture,
    host: FakeHost,
    path: PathBuf,
    pool: Pool,
}

impl Slot {
    fn new() -> Self {
        let fixture = Fixture::new();
        fs::write(fixture.main.join(".env"), "TOKEN=main\n").expect("env");
        fs::write(fixture.main.join("user.bazelrc"), COMMON).expect("bazelrc");
        include_files(&fixture, ".env\nuser.bazelrc\n");
        dx_testing::write(
            &fixture.main.join(".git/info/exclude"),
            ".cache/\n.dx/local/\nnotes/\n",
        );
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.live(10);
        let path = ops::add(&pool, &host, &who("s1", 10), &create("feature/a"))
            .expect("add")
            .path;
        drop(dx_test_git::git_ok(
            &path,
            &path,
            &["push", "--quiet", "-u", "origin", "feature/a"],
        ));
        dx_testing::write(&state::local_dir(&path).join(state::SYNC_TARGETS), "x");
        Self {
            fixture,
            host,
            path,
            pool,
        }
    }

    fn add_again(&self) {
        let again = ops::add(
            &self.pool,
            &self.host,
            &who("s1", 10),
            &existing("feature/a"),
        )
        .expect("add again");
        assert_eq!(again.path, self.path);
    }

    fn forget_copies(&self) {
        let admin = git::admin_dir(&self.path).expect("admin dir");
        fs::remove_file(admin.join("dx-copies")).expect("record");
    }

    fn main_file(&self, name: &str) -> PathBuf {
        self.fixture.main.join(name)
    }

    fn old_state(&self, name: &str) -> PathBuf {
        self.path.join(state::KEPT_DIR).join(name)
    }

    fn release(&self) -> Result<ops::Released, crate::WorktreeError> {
        ops::release(&self.pool, &self.host, &who("s1", 10), &self.path, false)
    }

    fn set_slot_rc(&self, lines: &[&str]) {
        *self.host.slot_rc.lock().expect("slot rc") =
            lines.iter().map(|line| (*line).to_owned()).collect();
    }
}

fn append(path: &Path, text: &str) {
    let before = fs::read_to_string(path).expect("read");
    fs::write(path, format!("{before}{text}")).expect("append");
}

fn write_stat_cache(slot: &Slot, name: &str) {
    let file = slot.old_state(name);
    fs::create_dir_all(file.parent().expect("parent")).expect("dir");
    let read = digest_table::digests_cached_in(&file, &slot.path, &[".gitignore".to_owned()]);
    assert!(read.is_some() && file.is_file(), "{name}");
}

#[test]
fn release_removes_what_dx_wrote() {
    let cases: [(&str, Arrange); 7] = [
        ("fresh copies", |_| {}),
        ("the main checkout's files changed later", |slot| {
            fs::write(slot.main_file(".env"), "TOKEN=other\n").expect("env");
            fs::write(slot.main_file("user.bazelrc"), "common --config=new\n").expect("bazelrc");
        }),
        ("dx would write other settings today", |slot| {
            slot.set_slot_rc(&["startup --max_idle_secs=5"]);
        }),
        ("the settings changed and add ran again", |slot| {
            slot.set_slot_rc(&["startup --max_idle_secs=5"]);
            slot.add_again();
            slot.set_slot_rc(&[]);
        }),
        ("no record, from an older dx", Slot::forget_copies),
        ("no record, and fewer settings than today", |slot| {
            slot.forget_copies();
            slot.set_slot_rc(&[SLOT_RC_LINE, HEAP]);
        }),
        ("the state of a dx from before .cache/dx", |slot| {
            write_stat_cache(slot, state::INPUT_STAT_CACHE);
            write_stat_cache(
                slot,
                &format!("{}/{}", state::OVERRIDE_STAT_CACHES, "ab".repeat(32)),
            );
            dx_testing::write(
                &slot.old_state(state::DX_BUILD),
                format!("{}\n/opt/dx\n120 170 9 170.5", "cd".repeat(32)),
            );
            let pool_dir = slot.path.parent().expect("pool");
            for dir in [slot.path.as_path(), pool_dir] {
                dx_testing::write(
                    &dir.join(state::KEPT_DIR).join(state::QUALITY_SET),
                    "go,rust\n",
                );
            }
        }),
    ];
    for (name, arrange) in cases {
        let slot = Slot::new();
        arrange(&slot);
        let released = slot.release();
        assert!(released.is_ok(), "{name}: {released:?}");
    }
}

#[test]
fn release_names_each_file_a_person_made_or_changed() {
    let bazelrc = "user.bazelrc";
    let cases: [(&str, &str, Arrange); 13] = [
        ("a line added to user.bazelrc", bazelrc, |slot| {
            append(&slot.path.join("user.bazelrc"), "build --jobs=3\n");
        }),
        ("a changed setting of dx", bazelrc, |slot| {
            let file = slot.path.join("user.bazelrc");
            let text = fs::read_to_string(&file).expect("read");
            fs::write(&file, text.replace("1800", "7")).expect("edit");
        }),
        ("a changed setting of dx, no record", bazelrc, |slot| {
            slot.forget_copies();
            let file = slot.path.join("user.bazelrc");
            let text = fs::read_to_string(&file).expect("read");
            fs::write(&file, text.replace("1800", "7")).expect("edit");
        }),
        ("an edit that add kept", bazelrc, |slot| {
            append(&slot.path.join("user.bazelrc"), "build --jobs=3\n");
            slot.add_again();
        }),
        ("an edited copy", ".env", |slot| {
            append(&slot.path.join(".env"), "MINE=1\n");
        }),
        ("a copy whose original is gone", ".env", |slot| {
            fs::remove_file(slot.main_file(".env")).expect("gone");
        }),
        ("a new directory", "notes/", |slot| {
            dx_testing::write(&slot.path.join("notes/todo.txt"), "x\n");
        }),
        ("a file beside dx's cache", ".cache/todo.txt", |slot| {
            dx_testing::write(&slot.path.join(".cache/todo.txt"), "x\n");
        }),
        ("fuzz input", ".cache/dx/fuzz/crash", |slot| {
            dx_testing::write(&slot.path.join(".cache/dx/fuzz/crash"), "x\n");
        }),
        ("an unknown file", ".dx/local/todo.txt", |slot| {
            dx_testing::write(&slot.old_state("todo.txt"), "x\n");
        }),
        ("an edited build record", ".dx/local/dx_build", |slot| {
            dx_testing::write(
                &slot.old_state(state::DX_BUILD),
                format!("{}\n/opt/dx\n120 170\nmine", "cd".repeat(32)),
            );
        }),
        (
            "an edited stat cache",
            ".dx/local/input_stat_cache",
            |slot| {
                write_stat_cache(slot, state::INPUT_STAT_CACHE);
                let file = slot.old_state(state::INPUT_STAT_CACHE);
                let mut bytes = fs::read(&file).expect("cache");
                bytes.extend_from_slice(b"mine");
                fs::write(&file, bytes).expect("edit");
            },
        ),
        ("another quality set", ".dx/local/quality_set", |slot| {
            let pool_dir = slot.path.parent().expect("pool");
            for (dir, text) in [(slot.path.as_path(), "mine\n"), (pool_dir, "go,rust\n")] {
                dx_testing::write(&dir.join(state::KEPT_DIR).join(state::QUALITY_SET), text);
            }
        }),
    ];
    for (name, blocking, arrange) in cases {
        let slot = Slot::new();
        arrange(&slot);
        let refused = slot.release().expect_err(name);
        assert_eq!(refused.code, ErrorCode::IgnoredFiles, "{name}");
        assert_eq!(
            refused.message,
            format!(
                "slot 1 at {} has ignored files that would be deleted; move them out or pass --force: {blocking}",
                slot.path.display()
            ),
            "{name}"
        );
        assert!(slot.path.join(blocking).exists(), "{name}");
    }
}

#[test]
fn a_long_list_of_blocking_files_is_cut() {
    let slot = Slot::new();
    for index in 10..22 {
        dx_testing::write(&slot.old_state(&format!("{index}.txt")), "x\n");
    }
    let refused = slot.release().expect_err("kept");
    assert!(
        refused.message.contains(".dx/local/10.txt, "),
        "{}",
        refused.message
    );
    assert!(
        refused.message.ends_with(".dx/local/19.txt and 2 more"),
        "{}",
        refused.message
    );
}
