use super::*;
use crate::ChildStatus;
use crate::runner::runner_tests::cancelling_with;
use core::cell::RefCell;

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
            let diff = argv.iter().any(|arg| arg == "--diff");
            for module in [cwd.join(ROOT_MODULE), cwd.join("deps/x.MODULE.bazel")] {
                let Ok(text) = fs::read_to_string(&module) else {
                    continue;
                };
                if text.contains("untidy") {
                    if diff {
                        return Ok(ChildStatus::exited(if self.exit == 0i32 {
                            1
                        } else {
                            self.exit
                        }));
                    }
                    fs::write(&module, text.replace("untidy", "tidy"))?;
                }
            }
            return Ok(ChildStatus::exited(self.exit));
        }
        if argv.iter().any(|arg| arg == "--lockfile_mode=error") {
            let module = fs::read_to_string(cwd.join("MODULE.bazel"))?;
            let current = fs::read_to_string(cwd.join(ROOT_LOCK))? == format!("lock of {module}");
            return Ok(ChildStatus::exited(if current { self.exit } else { 48 }));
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
    let scratch = dx_test_scratch::tempdir("dx-root-lock-");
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
    let scratch = dx_test_scratch::tempdir("dx-root-lock-argv-");
    fs::write(scratch.path().join("MODULE.bazel"), "m").unwrap();
    fs::write(scratch.path().join(ROOT_LOCK), "lock of m").unwrap();
    let bazel = FakeBazel::exiting(0);
    let _outcome = refresh(&bazel, scratch.path(), &head()).unwrap();
    assert!(ran(&bazel, &["mod", "deps", "--lockfile_mode=update"]));
}

#[test]
fn the_check_fails_a_stale_lock_without_writing_it() {
    let scratch = dx_test_scratch::tempdir("dx-root-lock-check-");
    for (name, module, outcome) in [
        ("stale", "new", Freshness::Stale { code: 48i32 }),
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
fn the_check_reports_a_failed_fetch_as_an_error_not_a_stale_lock() {
    let scratch = dx_test_scratch::tempdir("dx-root-lock-fetch-");
    fs::write(scratch.path().join("MODULE.bazel"), "old").unwrap();
    fs::write(scratch.path().join(ROOT_LOCK), "lock of old").unwrap();
    for code in [32i32, 36i32, 37i32] {
        let got = check(&FakeBazel::exiting(code), scratch.path(), &head());
        assert!(
            matches!(got, Err(RefreshError::Exited { code: exited, .. }) if exited == code),
            "exit {code}: {got:?}"
        );
    }
}

fn tidy_cases() -> [TidyCase; 10] {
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
            "stale",
            "untidy",
            None,
            false,
            48i32,
            Ok(Tidiness::Stale { code: 48i32 }),
            "untidy",
            None,
        ),
        (
            "applied stale",
            "untidy",
            None,
            true,
            48i32,
            Err(48i32),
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
fn the_tidy_check_leaves_an_untidy_module_and_the_apply_keeps_the_tidied_one() {
    let scratch = dx_test_scratch::tempdir("dx-root-lock-tidy-");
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
        let step: &[&str] = if apply {
            &["mod", "tidy", "--lockfile_mode=update"]
        } else {
            &["mod", "tidy", "--diff", "--lockfile_mode=error"]
        };
        assert!(ran(&bazel, step), "{name}");
    }
    let absent = scratch.path().join("absent");
    fs::create_dir_all(&absent).unwrap();
    assert_eq!(
        tidy(&FakeBazel::exiting(0), &absent, &head(), false),
        Ok(Tidiness::Absent)
    );
}

static AT_STOP: std::sync::Mutex<Option<(PathBuf, String)>> = std::sync::Mutex::new(None);

struct Interrupted;

impl Runner for Interrupted {
    runner_head!();

    fn run(&self, _argv: &[String], cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        fs::write(cwd.join(ROOT_MODULE), "partial")?;
        cancelling_with(|_| {
            if let Some((path, seen)) = AT_STOP.lock().expect("stop record").as_mut() {
                *seen = fs::read_to_string(path).expect("module at stop");
            }
        })
        .run(&crate::lib_tests::probe_argv(&["--exit-code=0"]), cwd, &[])
    }

    runner_tail!();
}

#[test]
fn a_stop_during_tidy_waits_until_the_module_file_is_restored() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-root-lock-stop-");
    let module = scratch.path().join(ROOT_MODULE);
    fs::write(&module, "module(name = \"m\")\n").expect("module");
    *AT_STOP.lock().expect("stop record") = Some((module, String::new()));
    let tidied = tidy(&Interrupted, scratch.path(), &head(), true);
    assert!(
        matches!(tidied, Err(RefreshError::Signaled { .. })),
        "{tidied:?}"
    );
    let seen = AT_STOP
        .lock()
        .expect("stop record")
        .take()
        .map(|(_, seen)| seen);
    assert_eq!(seen.as_deref(), Some("module(name = \"m\")\n"));
}
