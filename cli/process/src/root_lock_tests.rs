use super::*;
use crate::ChildStatus;
use core::cell::RefCell;
use std::fs;

const INCLUDE: &str = "include(\"//deps:x.MODULE.bazel\")\n";

type TidyCase = (
    &'static str,
    &'static str,
    Option<&'static str>,
    bool,
    i32,
    Result<Tidiness, i32>,
    &'static str,
    Option<&'static str>,
);

struct FakeBazel {
    argv: RefCell<Vec<String>>,
    exit: i32,
    writes: RefCell<usize>,
}

impl FakeBazel {
    fn exiting(exit: i32) -> Self {
        Self {
            argv: RefCell::new(Vec::new()),
            exit,
            writes: RefCell::new(0),
        }
    }
}

impl Runner for FakeBazel {
    runner_head!();

    fn run(&self, argv: &[String], cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        *self.argv.borrow_mut() = argv.to_vec();
        if argv.iter().any(|arg| arg == "tidy") {
            for module in [cwd.join(ROOT_MODULE), cwd.join("deps/x.MODULE.bazel")] {
                let Ok(text) = fs::read_to_string(&module) else {
                    continue;
                };
                if text.contains("untidy") {
                    fs::write(&module, text.replace("untidy", "tidy"))?;
                }
            }
            return Ok(ChildStatus::exited(self.exit));
        }
        if argv.iter().any(|arg| arg == CRATE_DIGEST_CHECK)
            && fs::read_to_string(cwd.join("cargo-bazel-lock.json"))? != "digest of crates"
        {
            return Ok(ChildStatus::exited(41));
        }
        if argv.iter().any(|arg| arg == "--lockfile_mode=error") {
            let module = fs::read_to_string(cwd.join("MODULE.bazel"))?;
            let current = fs::read_to_string(cwd.join(ROOT_LOCK))? == format!("lock of {module}");
            return Ok(ChildStatus::exited(if current { self.exit } else { 37 }));
        }
        if self.exit == 0i32 {
            let module = fs::read_to_string(cwd.join("MODULE.bazel"))?;
            let lock = cwd.join(ROOT_LOCK);
            let fresh = format!("lock of {module}");
            if fs::read_to_string(&lock)? != fresh {
                fs::write(&lock, fresh)?;
                let mut writes = self.writes.borrow_mut();
                *writes = writes.saturating_add(1);
            }
        }
        Ok(ChildStatus::exited(self.exit))
    }

    runner_tail!();
}

fn ran(bazel: &FakeBazel, words: &[&str]) -> bool {
    bazel
        .argv
        .borrow()
        .windows(words.len())
        .any(|window| window == words)
}

fn head() -> BazelHead {
    BazelHead {
        startup: Vec::new(),
        options: Vec::new(),
        settings: Vec::new(),
    }
}

#[test]
fn the_refresh_rewrites_a_stale_lock_and_leaves_a_fresh_one_alone() {
    let scratch = dx_test_scratch::scratch("dx-root-lock-").unwrap();
    for (name, module, lock, exit, outcome, writes) in [
        (
            "edited",
            "new",
            Some("lock of old"),
            0i32,
            Ok(RootLock::Rewritten),
            1,
        ),
        (
            "unchanged",
            "same",
            Some("lock of same"),
            0i32,
            Ok(RootLock::Unchanged),
            0,
        ),
        ("untracked", "same", None, 0i32, Ok(RootLock::Absent), 0),
        ("failed", "new", Some("lock of old"), 1i32, Err(1i32), 0),
    ] {
        let dir = scratch.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("MODULE.bazel"), module).unwrap();
        if let Some(text) = lock {
            fs::write(dir.join(ROOT_LOCK), text).unwrap();
        }
        let bazel = FakeBazel::exiting(exit);
        let got = refresh(&bazel, &dir, &head()).map_err(|error| {
            let RefreshError::Exited { code, argv: _argv } = error else {
                panic!("{name}: {error}");
            };
            code
        });
        assert_eq!(got, outcome, "{name}");
        assert_eq!(*bazel.writes.borrow(), writes, "{name}");
    }
}

#[test]
fn the_refresh_runs_mod_deps_in_update_mode() {
    let scratch = dx_test_scratch::scratch("dx-root-lock-argv-").unwrap();
    fs::write(scratch.path().join("MODULE.bazel"), "m").unwrap();
    fs::write(scratch.path().join(ROOT_LOCK), "lock of m").unwrap();
    let bazel = FakeBazel::exiting(0);
    let _outcome = refresh(&bazel, scratch.path(), &head()).unwrap();
    assert!(ran(&bazel, &["mod", "deps", "--lockfile_mode=update"]));
}

#[test]
fn the_check_fails_a_stale_lock_without_writing_it() {
    let scratch = dx_test_scratch::scratch("dx-root-lock-check-").unwrap();
    for (name, module, outcome) in [
        ("stale", "new", Freshness::Stale { code: 37i32 }),
        ("current", "old", Freshness::Current),
    ] {
        let dir = scratch.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("MODULE.bazel"), module).unwrap();
        fs::write(dir.join(ROOT_LOCK), "lock of old").unwrap();
        let bazel = FakeBazel::exiting(0);
        assert_eq!(check(&bazel, &dir, &head()), Ok(outcome), "{name}");
        assert_eq!(
            fs::read(dir.join(ROOT_LOCK)).unwrap(),
            b"lock of old",
            "{name}"
        );
        assert!(
            ran(&bazel, &["mod", "deps", "--lockfile_mode=error"]),
            "{name}"
        );
    }
    let absent = scratch.path().join("absent");
    fs::create_dir_all(&absent).unwrap();
    assert_eq!(
        check(&FakeBazel::exiting(0), &absent, &head()),
        Ok(Freshness::Absent)
    );
}

#[test]
fn the_crate_digest_check_fails_a_stale_crate_lock() {
    let scratch = dx_test_scratch::scratch("dx-root-lock-digest-").unwrap();
    for (name, crates, outcome) in [
        (
            "stale",
            "digest of old crates",
            Freshness::Stale { code: 41i32 },
        ),
        ("current", "digest of crates", Freshness::Current),
    ] {
        let dir = scratch.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("MODULE.bazel"), "m").unwrap();
        fs::write(dir.join(ROOT_LOCK), "lock of m").unwrap();
        fs::write(dir.join("cargo-bazel-lock.json"), crates).unwrap();
        let bazel = FakeBazel::exiting(0);
        assert_eq!(crate_digests(&bazel, &dir, &head()), Ok(outcome), "{name}");
        assert!(
            ran(
                &bazel,
                &["mod", "deps", "--lockfile_mode=error", CRATE_DIGEST_CHECK]
            ),
            "{name}"
        );
    }
}

fn tidy_cases() -> [TidyCase; 8] {
    [
        (
            "untidy",
            "untidy",
            None,
            false,
            0i32,
            Ok(Tidiness::Untidy),
            "untidy",
            None,
        ),
        (
            "tidy",
            "tidy",
            None,
            false,
            0i32,
            Ok(Tidiness::Tidy),
            "tidy",
            None,
        ),
        (
            "applied",
            "untidy",
            None,
            true,
            0i32,
            Ok(Tidiness::Tidied),
            "tidy",
            None,
        ),
        (
            "applied tidy",
            "tidy",
            None,
            true,
            0i32,
            Ok(Tidiness::Tidy),
            "tidy",
            None,
        ),
        (
            "failed",
            "untidy",
            None,
            true,
            3i32,
            Err(3i32),
            "untidy",
            None,
        ),
        (
            "untidy include",
            INCLUDE,
            Some("untidy"),
            false,
            0i32,
            Ok(Tidiness::Untidy),
            INCLUDE,
            Some("untidy"),
        ),
        (
            "applied include",
            INCLUDE,
            Some("untidy"),
            true,
            0i32,
            Ok(Tidiness::Tidied),
            INCLUDE,
            Some("tidy"),
        ),
        (
            "failed include",
            INCLUDE,
            Some("untidy"),
            true,
            3i32,
            Err(3i32),
            INCLUDE,
            Some("untidy"),
        ),
    ]
}

#[test]
fn the_tidy_check_restores_an_untidy_module_and_the_apply_keeps_the_tidied_one() {
    let scratch = dx_test_scratch::scratch("dx-root-lock-tidy-").unwrap();
    for (name, module, included, apply, exit, outcome, left_module, left_included) in tidy_cases() {
        let dir = scratch.path().join(name);
        fs::create_dir_all(dir.join("deps")).unwrap();
        fs::write(dir.join(ROOT_MODULE), module).unwrap();
        if let Some(text) = included {
            fs::write(dir.join("deps/x.MODULE.bazel"), text).unwrap();
        }
        let bazel = FakeBazel::exiting(exit);
        let got = tidy(&bazel, &dir, &head(), apply).map_err(|error| {
            let RefreshError::Exited { code, argv: _argv } = error else {
                panic!("{name}: {error}");
            };
            code
        });
        assert_eq!(got, outcome, "{name}");
        assert_eq!(
            fs::read_to_string(dir.join(ROOT_MODULE)).unwrap(),
            left_module,
            "{name}"
        );
        assert_eq!(
            fs::read_to_string(dir.join("deps/x.MODULE.bazel")).ok(),
            left_included.map(str::to_owned),
            "{name}"
        );
        let mode = if apply {
            "--lockfile_mode=update"
        } else {
            "--lockfile_mode=error"
        };
        assert!(ran(&bazel, &["mod", "tidy", mode]), "{name}");
    }
    let absent = scratch.path().join("absent");
    fs::create_dir_all(&absent).unwrap();
    assert_eq!(
        tidy(&FakeBazel::exiting(0), &absent, &head(), false),
        Ok(Tidiness::Absent)
    );
}
