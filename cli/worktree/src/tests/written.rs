use super::support::*;
use crate::git;
use crate::ops;
use crate::pool::Pool;
use crate::written;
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
            ".cache/\n.dx/local/\nnotes/\n*.mine\n",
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

    fn edit_during_add(&self, name: &str) {
        let file = self.path.join(name);
        *self.host.on_slot_rc.lock().expect("hook") =
            Some(Box::new(move || append(&file, "# mine\n")));
        self.add_again();
        assert!(self.host.on_slot_rc.lock().expect("hook").is_none());
        let text = fs::read_to_string(self.path.join(name)).expect("read");
        assert!(text.ends_with("# mine\n"), "{name}: {text}");
    }

    fn save_while_add_makes_bazelrc(&self, before: fn(&Path), takes: fn(&Path) -> bool) {
        let file = self.path.join("user.bazelrc");
        fs::write(&file, "# mine\n").expect("save");
        before(&file);
        let wrote = ops::write_only_slot_settings(&self.host, &self.path, &|| takes(&file));
        let text = fs::read_to_string(&file).expect("read");
        assert_eq!((wrote.expect("write"), text.as_str()), (None, "# mine\n"));
    }

    fn save_before_first_copy(&self, name: &str) {
        self.forget_copies();
        let file = self.path.join(name);
        fs::write(&file, "# mine\n").expect("save");
        let _copied = ops::copy_includes(&self.host, &self.fixture.main, &self.path).expect("copy");
        assert_eq!(fs::read_to_string(&file).expect("read"), "# mine\n");
        assert_eq!(written::copies(&self.path).expect("copies").get(name), None);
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

fn write_build_record(slot: &Slot, key: &str, binary: &Path, stamp: &str) {
    dx_testing::write(
        &slot.old_state(state::DX_BUILD),
        format!("{key}\n{}\n{stamp}", binary.display()),
    );
}

fn rewrite_bazelrc(slot: &Slot, from: &str, to: &str) {
    let file = slot.path.join("user.bazelrc");
    let text = fs::read_to_string(&file).expect("read");
    let edited = text.replace(from, to);
    assert_ne!(edited, text);
    fs::write(&file, edited).expect("edit");
}

fn assert_named(cases: &[(&str, &str, Arrange)]) {
    for &(name, blocking, arrange) in cases {
        let slot = Slot::new();
        arrange(&slot);
        let refused = slot.release().expect_err(name);
        assert_eq!(refused.code, ErrorCode::IgnoredFiles, "{name}");
        assert_eq!(
            refused.message,
            format!(
                "slot 1 at {} has ignored files, here or in a submodule, that would be deleted; move them out or pass --force: {blocking}",
                slot.path.display()
            ),
            "{name}"
        );
        assert!(slot.path.join(blocking).exists(), "{name}");
    }
}

fn write_stat_cache(slot: &Slot, name: &str) {
    let file = slot.old_state(name);
    fs::create_dir_all(file.parent().expect("parent")).expect("dir");
    let read = digest_table::digests_cached_in(&file, &slot.path, &[".gitignore".to_owned()]);
    assert!(read.is_some() && file.is_file(), "{name}");
}

#[test]
fn release_removes_what_dx_wrote() {
    let cases: [(&str, Arrange); 8] = [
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
        ("the main checkout has no user.bazelrc", |slot| {
            fs::remove_file(slot.main_file("user.bazelrc")).expect("main");
            fs::remove_file(slot.path.join("user.bazelrc")).expect("slot");
            slot.add_again();
            assert!(slot.path.join("user.bazelrc").is_file());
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
            let binary = slot.main_file("dx");
            write_build_record(slot, &"cd".repeat(32), &binary, "120 170 9 170.5");
            dx_testing::write(&slot.old_state(state::SYNC_LOCK), "");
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
    let cases: [(&str, &str, Arrange); 19] = [
        ("a line added to user.bazelrc", bazelrc, |slot| {
            append(&slot.path.join("user.bazelrc"), "build --jobs=3\n");
        }),
        ("a changed setting of dx", bazelrc, |slot| {
            rewrite_bazelrc(slot, "1800", "7");
        }),
        ("a changed setting of dx, no record", bazelrc, |slot| {
            slot.forget_copies();
            rewrite_bazelrc(slot, "1800", "7");
        }),
        ("a line added to user.bazelrc, no record", bazelrc, |slot| {
            slot.forget_copies();
            append(&slot.path.join("user.bazelrc"), "build --jobs=3\n");
        }),
        ("a removed setting of dx", bazelrc, |slot| {
            slot.set_slot_rc(&[SLOT_RC_LINE, HEAP]);
            slot.add_again();
            rewrite_bazelrc(slot, &format!("{HEAP}\n"), "");
        }),
        (
            "settings of dx in another order, no record",
            bazelrc,
            |slot| {
                slot.set_slot_rc(&[SLOT_RC_LINE, HEAP]);
                slot.add_again();
                slot.forget_copies();
                rewrite_bazelrc(
                    slot,
                    &format!("{SLOT_RC_LINE}\n{HEAP}\n"),
                    &format!("{HEAP}\n{SLOT_RC_LINE}\n"),
                );
            },
        ),
        ("a user.bazelrc whose original is gone", bazelrc, |slot| {
            fs::remove_file(slot.main_file("user.bazelrc")).expect("gone");
        }),
        ("an edit of the same length, no record", ".env", |slot| {
            slot.forget_copies();
            fs::write(slot.path.join(".env"), "TOKEN=mine\n").expect("edit");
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
            let binary = slot.main_file("dx");
            write_build_record(slot, &"cd".repeat(32), &binary, "120 170\nmine");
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
        ("a lock file with text", ".dx/local/sync.lock", |slot| {
            dx_testing::write(&slot.old_state(state::SYNC_LOCK), "mine\n");
        }),
        ("another quality set", ".dx/local/quality_set", |slot| {
            let pool_dir = slot.path.parent().expect("pool");
            for (dir, text) in [(slot.path.as_path(), "mine\n"), (pool_dir, "go,rust\n")] {
                dx_testing::write(&dir.join(state::KEPT_DIR).join(state::QUALITY_SET), text);
            }
        }),
    ];
    assert_named(&cases);
}

#[test]
fn release_names_a_file_edited_while_add_ran() {
    let cases: [(&str, &str, Arrange); 9] = [
        ("before add first copies it", ".env", |slot| {
            slot.save_before_first_copy(".env");
        }),
        ("before add first writes it", "user.bazelrc", |slot| {
            slot.save_before_first_copy("user.bazelrc");
        }),
        (
            "before add refreshes the settings",
            "user.bazelrc",
            |slot| {
                slot.set_slot_rc(&[SLOT_RC_LINE, HEAP]);
                slot.edit_during_add("user.bazelrc");
            },
        ),
        ("just before add makes the file", "user.bazelrc", |slot| {
            slot.save_while_add_makes_bazelrc(|_| {}, |_| true);
        }),
        (
            "while add asks git about the file",
            "user.bazelrc",
            |slot| {
                slot.save_while_add_makes_bazelrc(
                    |file| fs::remove_file(file).expect("slot"),
                    |file| {
                        append(file, "# mine\n");
                        true
                    },
                );
            },
        ),
        ("while add makes the file", "user.bazelrc", |slot| {
            fs::remove_file(slot.path.join("user.bazelrc")).expect("slot");
            slot.edit_during_add("user.bazelrc");
        }),
        (
            "while add has no settings to write",
            "user.bazelrc",
            |slot| {
                slot.set_slot_rc(&[]);
                fs::remove_file(slot.path.join("user.bazelrc")).expect("slot");
                slot.edit_during_add("user.bazelrc");
            },
        ),
        ("after add copied it", ".env", |slot| {
            let _released = slot.release().expect("release");
            slot.edit_during_add(".env");
        }),
        ("before add records what it wrote", "user.bazelrc", |slot| {
            let file = slot.path.join("user.bazelrc");
            let wrote = dx_digest::sha256_file_hex(&file).expect("digest");
            append(&file, "# mine\n");
            written::remember(&slot.path, &[("user.bazelrc", wrote)]).expect("record");
        }),
    ];
    assert_named(&cases);
}

#[test]
fn release_names_files_that_only_look_like_those_of_dx() {
    let cases: [(&str, &str, Arrange); 10] = [
        ("beside user.bazelrc", "user.bazelrc.mine", |slot| {
            let copy = slot.path.join("user.bazelrc");
            let _bytes = fs::copy(&copy, slot.path.join("user.bazelrc.mine")).expect("copy");
        }),
        ("beside a copy", ".env.mine", |slot| {
            let _bytes =
                fs::copy(slot.path.join(".env"), slot.path.join(".env.mine")).expect("copy");
        }),
        ("beside .cache/dx", ".cache/dx.txt", |slot| {
            dx_testing::write(&slot.path.join(".cache/dx.txt"), "x\n");
        }),
        ("beside the preset", ".dx/bazelrc.txt", |slot| {
            append(&slot.main_file(".git/info/exclude"), ".dx/\n");
            dx_testing::write(&slot.path.join(state::PRESET), "x\n");
            dx_testing::write(&slot.path.join(".dx/bazelrc.txt"), "x\n");
        }),
        (
            "beside a stat cache",
            ".dx/local/input_stat_cache.txt",
            |slot| write_stat_cache(slot, "input_stat_cache.txt"),
        ),
        (
            "no digest as its name",
            ".dx/local/override_stat_caches/todo",
            |slot| write_stat_cache(slot, &format!("{}/todo", state::OVERRIDE_STAT_CACHES)),
        ),
        ("no digest in the record", ".dx/local/dx_build", |slot| {
            write_build_record(slot, "mine", &slot.main_file("dx"), "120 170");
        }),
        ("no stamp in the record", ".dx/local/dx_build", |slot| {
            let binary = slot.main_file("dx");
            write_build_record(slot, &"cd".repeat(32), &binary, "120 mine");
        }),
        ("no binary in the record", ".dx/local/dx_build", |slot| {
            write_build_record(slot, &"cd".repeat(32), Path::new("mine"), "120 170");
        }),
        (
            "a quality set the pool lacks",
            ".dx/local/quality_set",
            |slot| {
                dx_testing::write(&slot.old_state(state::QUALITY_SET), "go,rust\n");
            },
        ),
    ];
    assert_named(&cases);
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
