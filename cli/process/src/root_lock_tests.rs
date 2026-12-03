use super::*;
use crate::ChildStatus;
use std::cell::RefCell;

struct FakeBazel {
    exit: i32,
    writes: RefCell<usize>,
    argv: RefCell<Vec<String>>,
}

impl FakeBazel {
    fn exiting(exit: i32) -> Self {
        Self {
            exit,
            writes: RefCell::new(0),
            argv: RefCell::new(Vec::new()),
        }
    }
}

impl Runner for FakeBazel {
    fn run(&self, argv: &[String], cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        *self.argv.borrow_mut() = argv.to_vec();
        if argv.iter().any(|arg| arg == "tidy") {
            for module in [cwd.join(ROOT_MODULE), cwd.join("deps/x.MODULE.bazel")] {
                let Ok(text) = std::fs::read_to_string(&module) else {
                    continue;
                };
                if text.contains("untidy") {
                    std::fs::write(&module, text.replace("untidy", "tidy"))?;
                }
            }
            return Ok(ChildStatus::exited(self.exit));
        }
        if argv.iter().any(|arg| arg == CRATE_DIGEST_CHECK)
            && std::fs::read_to_string(cwd.join("cargo-bazel-lock.json"))? != "digest of crates"
        {
            return Ok(ChildStatus::exited(41));
        }
        if argv.iter().any(|arg| arg == "--lockfile_mode=error") {
            let module = std::fs::read_to_string(cwd.join("MODULE.bazel"))?;
            let current =
                std::fs::read_to_string(cwd.join(ROOT_LOCK))? == format!("lock of {module}");
            return Ok(ChildStatus::exited(if current { self.exit } else { 37 }));
        }
        if self.exit == 0 {
            let module = std::fs::read_to_string(cwd.join("MODULE.bazel"))?;
            let lock = cwd.join(ROOT_LOCK);
            let fresh = format!("lock of {module}");
            if std::fs::read_to_string(&lock)? != fresh {
                std::fs::write(&lock, fresh)?;
                *self.writes.borrow_mut() += 1;
            }
        }
        Ok(ChildStatus::exited(self.exit))
    }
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
            0,
            Ok(RootLock::Rewritten),
            1,
        ),
        (
            "unchanged",
            "same",
            Some("lock of same"),
            0,
            Ok(RootLock::Unchanged),
            0,
        ),
        ("untracked", "same", None, 0, Ok(RootLock::Absent), 0),
        ("failed", "new", Some("lock of old"), 1, Err(1), 0),
    ] {
        let dir = scratch.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("MODULE.bazel"), module).unwrap();
        if let Some(lock) = lock {
            std::fs::write(dir.join(ROOT_LOCK), lock).unwrap();
        }
        let bazel = FakeBazel::exiting(exit);
        let got = refresh(&bazel, &dir, &head()).map_err(|error| {
            let RefreshError::Exited { code, .. } = error else {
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
    std::fs::write(scratch.path().join("MODULE.bazel"), "m").unwrap();
    std::fs::write(scratch.path().join(ROOT_LOCK), "lock of m").unwrap();
    let bazel = FakeBazel::exiting(0);
    refresh(&bazel, scratch.path(), &head()).unwrap();
    let argv = bazel.argv.borrow();
    let at = argv.iter().position(|arg| arg == "mod").unwrap();
    assert_eq!(
        argv.get(at..).unwrap(),
        ["mod", "deps", "--lockfile_mode=update"]
    );
}

#[test]
fn the_check_fails_a_stale_lock_without_writing_it() {
    let scratch = dx_test_scratch::scratch("dx-root-lock-check-").unwrap();
    for (name, module, outcome) in [
        ("stale", "new", Freshness::Stale { code: 37 }),
        ("current", "old", Freshness::Current),
    ] {
        let dir = scratch.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("MODULE.bazel"), module).unwrap();
        std::fs::write(dir.join(ROOT_LOCK), "lock of old").unwrap();
        let bazel = FakeBazel::exiting(0);
        assert_eq!(check(&bazel, &dir, &head()), Ok(outcome), "{name}");
        assert_eq!(
            std::fs::read(dir.join(ROOT_LOCK)).unwrap(),
            b"lock of old",
            "{name}"
        );
        let argv = bazel.argv.borrow();
        let at = argv.iter().position(|arg| arg == "mod").unwrap();
        assert_eq!(
            argv.get(at..).unwrap(),
            ["mod", "deps", "--lockfile_mode=error"],
            "{name}"
        );
    }
    let absent = scratch.path().join("absent");
    std::fs::create_dir_all(&absent).unwrap();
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
            Freshness::Stale { code: 41 },
        ),
        ("current", "digest of crates", Freshness::Current),
    ] {
        let dir = scratch.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("MODULE.bazel"), "m").unwrap();
        std::fs::write(dir.join(ROOT_LOCK), "lock of m").unwrap();
        std::fs::write(dir.join("cargo-bazel-lock.json"), crates).unwrap();
        let bazel = FakeBazel::exiting(0);
        assert_eq!(crate_digests(&bazel, &dir, &head()), Ok(outcome), "{name}");
        let argv = bazel.argv.borrow();
        let at = argv.iter().position(|arg| arg == "mod").unwrap();
        assert_eq!(
            argv.get(at..).unwrap(),
            ["mod", "deps", "--lockfile_mode=error", CRATE_DIGEST_CHECK],
            "{name}"
        );
    }
}

#[test]
fn the_tidy_check_restores_an_untidy_module_and_the_apply_keeps_the_tidied_one() {
    let scratch = dx_test_scratch::scratch("dx-root-lock-tidy-").unwrap();
    let include = "include(\"//deps:x.MODULE.bazel\")\n";
    for (name, module, included, apply, exit, outcome, left_module, left_included) in [
        (
            "untidy",
            "untidy",
            None,
            false,
            0,
            Ok(Tidiness::Untidy),
            "untidy",
            None,
        ),
        (
            "tidy",
            "tidy",
            None,
            false,
            0,
            Ok(Tidiness::Tidy),
            "tidy",
            None,
        ),
        (
            "applied",
            "untidy",
            None,
            true,
            0,
            Ok(Tidiness::Tidied),
            "tidy",
            None,
        ),
        (
            "applied tidy",
            "tidy",
            None,
            true,
            0,
            Ok(Tidiness::Tidy),
            "tidy",
            None,
        ),
        ("failed", "untidy", None, true, 3, Err(3), "untidy", None),
        (
            "untidy include",
            include,
            Some("untidy"),
            false,
            0,
            Ok(Tidiness::Untidy),
            include,
            Some("untidy"),
        ),
        (
            "applied include",
            include,
            Some("untidy"),
            true,
            0,
            Ok(Tidiness::Tidied),
            include,
            Some("tidy"),
        ),
        (
            "failed include",
            include,
            Some("untidy"),
            true,
            3,
            Err(3),
            include,
            Some("untidy"),
        ),
    ] {
        let dir = scratch.path().join(name);
        std::fs::create_dir_all(dir.join("deps")).unwrap();
        std::fs::write(dir.join(ROOT_MODULE), module).unwrap();
        if let Some(included) = included {
            std::fs::write(dir.join("deps/x.MODULE.bazel"), included).unwrap();
        }
        let bazel = FakeBazel::exiting(exit);
        let got = tidy(&bazel, &dir, &head(), apply).map_err(|error| {
            let RefreshError::Exited { code, .. } = error else {
                panic!("{name}: {error}");
            };
            code
        });
        assert_eq!(got, outcome, "{name}");
        assert_eq!(
            std::fs::read_to_string(dir.join(ROOT_MODULE)).unwrap(),
            left_module,
            "{name}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("deps/x.MODULE.bazel")).ok(),
            left_included.map(str::to_owned),
            "{name}"
        );
        let argv = bazel.argv.borrow();
        let at = argv.iter().position(|arg| arg == "mod").unwrap();
        let mode = if apply {
            "--lockfile_mode=update"
        } else {
            "--lockfile_mode=error"
        };
        assert_eq!(argv.get(at..).unwrap(), ["mod", "tidy", mode], "{name}");
    }
    let absent = scratch.path().join("absent");
    std::fs::create_dir_all(&absent).unwrap();
    assert_eq!(
        tidy(&FakeBazel::exiting(0), &absent, &head(), false),
        Ok(Tidiness::Absent)
    );
}
