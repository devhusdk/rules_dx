extern crate alloc;

use alloc::rc::Rc;
use core::cell::Cell;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_apple_ops::sim_lock::hold;
use dx_apple_ops::test_sim::{claim, create, delete, lock_file, owner, release};
use dx_apple_ops::xcode::{GETCONF, Tools};
use dx_apple_ops_fake::{Fake, env, fail, ok};
use dx_test_scratch::KillOnDrop;

const RUNTIMES: &str = "== Runtimes ==
iOS 17.5 (17.5 - 21F79) - com.apple.CoreSimulator.SimRuntime.iOS-17-5
iOS 18.5 (18.5 - 22F77) - com.apple.CoreSimulator.SimRuntime.iOS-18-5
watchOS 11.5 (11.5 - 22T572) - com.apple.CoreSimulator.SimRuntime.watchOS-11-5
";

const CREATED: &str = "3C9D2E71-5B8A-4F06-9D1C-2A7E4B6F8031";

const OLD: &str = "0F4B8C2D-1A3E-4F5B-8C7D-9E0F1A2B3C4D";

const KEEP: &str = "7A8B9C0D-1E2F-4A5B-8C6D-7E8F9A0B1C2D";

fn tools(fake: &Fake) -> Tools<'_> {
    Tools {
        developer_dir: Some(PathBuf::from("/x/Developer")),
        runner: fake,
    }
}

fn request() -> impl Fn(&str) -> Option<String> {
    env(&[
        ("SIMULATOR_DEVICE_TYPE", "iPhone 16"),
        ("SIMULATOR_OS_VERSION", "18.5"),
    ])
}

fn devices() -> String {
    format!(
        "== Devices ==\n-- iOS 18.5 --\n    dx iPhone 16 iOS 18.5 pgid 4242 ({OLD}) (Shutdown)\n    dx iPhone 16 iOS 18.5 pgid 77 ({KEEP}) (Booted)\n    iPhone 16 (6B1E0A62-37C2-4E4D-9E27-0A4C1E2F3B10) (Shutdown)\n"
    )
}

fn simulator() -> Fake {
    Fake::new(|cmd| {
        let line = cmd.args.join(" ");
        if line == "simctl list runtimes available" {
            ok(RUNTIMES)
        } else if line == "simctl list devices available" {
            ok(&devices())
        } else if line.starts_with("simctl create") {
            ok(&format!("{CREATED}\n"))
        } else {
            ok("")
        }
    })
}

#[test]
fn owners_are_read_from_dx_names_only() {
    assert_eq!(owner("dx iPhone 16 iOS 18.5 pgid 4242"), Some(4_242i32));
    assert_eq!(owner("iPhone 16"), None);
    assert_eq!(owner("dx iPhone iOS 18.5 pgid x"), None);
    assert_eq!(owner("dx iPhone iOS abc pgid 1"), None);
}

#[test]
fn a_test_simulator_is_created_and_booted_on_the_exact_runtime() {
    let fake = simulator();
    let udid = create(&tools(&fake), &request(), 9, &|_| true).unwrap();
    assert_eq!(udid, CREATED);
    let log = fake.log();
    let created = log
        .iter()
        .position(|line| line == "simctl create dx iPhone 16 iOS 18.5 pgid 9 iPhone 16 com.apple.CoreSimulator.SimRuntime.iOS-18-5")
        .expect("create");
    let booted = log
        .iter()
        .position(|item| item == &format!("simctl bootstatus {CREATED} -b"))
        .expect("bootstatus");
    assert!(created < booted, "{log:?}");
}

#[test]
fn a_missing_test_runtime_fails_instead_of_using_the_sdk_runtime() {
    let fake = simulator();
    let wanted = env(&[
        ("SIMULATOR_DEVICE_TYPE", "iPhone 16"),
        ("SIMULATOR_OS_VERSION", "19.0"),
    ]);
    let failure = create(&tools(&fake), &wanted, 9, &|_| true).unwrap_err();
    assert_eq!(failure.code, 2);
    assert!(failure.message.starts_with(
        "no available iOS 19.0 simulator runtime com.apple.CoreSimulator.SimRuntime.iOS-19-0;"
    ));
    assert_eq!(fake.log(), ["simctl list runtimes available"]);
}

#[test]
fn a_request_needs_both_names_and_never_reuses() {
    let fake = simulator();
    let partial = env(&[("SIMULATOR_DEVICE_TYPE", "iPhone 16")]);
    assert_eq!(
        create(&tools(&fake), &partial, 9, &|_| true)
            .unwrap_err()
            .code,
        2
    );
    let reuse = env(&[
        ("SIMULATOR_DEVICE_TYPE", "iPhone 16"),
        ("SIMULATOR_OS_VERSION", "18.5"),
        ("SIMULATOR_REUSE_SIMULATOR", "1"),
    ]);
    let failure = create(&tools(&fake), &reuse, 9, &|_| true).unwrap_err();
    assert_eq!(
        failure.message,
        "test simulators are never reused; SIMULATOR_REUSE_SIMULATOR must be unset"
    );
    assert_eq!(fake.log(), Vec::<String>::new());
}

#[test]
fn a_test_simulator_that_cannot_boot_is_deleted() {
    let fake = Fake::new(|cmd| {
        let line = cmd.args.join(" ");
        if line == "simctl list runtimes available" {
            ok(RUNTIMES)
        } else if line.starts_with("simctl create") {
            ok(CREATED)
        } else if line.starts_with("simctl bootstatus") {
            fail(5, "boot failed")
        } else {
            ok("")
        }
    });
    let failure = create(&tools(&fake), &request(), 9, &|_| true).unwrap_err();
    assert_eq!(failure.code, 5);
    assert_eq!(
        fake.log().last().unwrap(),
        &format!("simctl delete {CREATED}")
    );
}

#[test]
fn a_simulator_left_by_a_dead_run_is_swept() {
    let fake = simulator();
    let asked = Rc::new(Cell::new(0i32));
    let seen = Rc::clone(&asked);
    let alive = move |group: i32| {
        seen.set(seen.get() + 1i32);
        group != 4_242i32
    };
    let _created = create(&tools(&fake), &request(), 9, &alive).unwrap();
    let log = fake.log();
    assert!(log.contains(&format!("simctl shutdown {OLD}")));
    assert!(log.contains(&format!("simctl delete {OLD}")));
    assert!(!log.iter().any(|line| line.contains(KEEP)));
    assert!(asked.get() > 0i32);
}

#[test]
fn a_failed_sweep_still_creates() {
    let fake = Fake::new(|cmd| {
        let line = cmd.args.join(" ");
        if line == "simctl list runtimes available" {
            ok(RUNTIMES)
        } else if line == "simctl list devices available" {
            fail(1, "boom")
        } else {
            ok(CREATED)
        }
    });
    assert_eq!(
        create(&tools(&fake), &request(), 9, &|_| true).unwrap(),
        CREATED
    );
}

#[test]
fn list_failures_keep_the_simctl_exit_code() {
    let fake = Fake::new(|_| fail(69, "no service"));
    let failure = create(&tools(&fake), &request(), 9, &|_| true).unwrap_err();
    assert_eq!(failure.code, 69);
    assert!(failure.message.contains("cannot list runtimes: no service"));
}

#[test]
fn a_test_simulator_is_shut_down_and_deleted_after_the_run() {
    let fake = simulator();
    assert_eq!(
        delete(&tools(&fake), &env(&[("SIMULATOR_UDID", CREATED)])),
        Ok(0)
    );
    assert_eq!(
        fake.log(),
        [
            format!("simctl shutdown {CREATED}"),
            format!("simctl delete {CREATED}")
        ]
    );
    let failure = delete(&tools(&fake), &env(&[])).unwrap_err();
    assert_eq!(
        failure.message,
        "SIMULATOR_UDID names the simulator to delete"
    );
}

#[test]
fn a_failed_delete_does_not_fail_the_test() {
    let fake = Fake::new(|cmd| {
        if cmd.args[1] == "delete" {
            fail(1, "busy")
        } else {
            ok("")
        }
    });
    assert_eq!(
        delete(&tools(&fake), &env(&[("SIMULATOR_UDID", CREATED)])),
        Ok(0)
    );
}

const APPS: &str = r#"{
    "com.apple.Bridge" =     {
        ApplicationType = System;
        CFBundleDisplayName = Watch;
        CFBundleIdentifier = "com.apple.Bridge";
        GroupContainers =         {
            "group.com.apple.bridge" = "file:///groups/bridge/";
        };
        SBAppTags =         (
        );
    };
    "dev.example.ledger" =     {
        ApplicationType = User;
        CFBundleIdentifier = "dev.example.ledger";
        GroupContainers =         {
            ApplicationType = User;
        };
    };
    ledger =     {
        ApplicationType = User;
    };
}
"#;

const HOLDER: &str = "//app:ledger_test (pid 4242, in /base/runfiles)";

fn declared(cache: &Path, apps: &'static str, broken: &'static str) -> Fake {
    let cache = format!("{}\n", cache.display());
    Fake::new(move |cmd| {
        if cmd.program == GETCONF {
            return ok(&cache);
        }
        match cmd.args[1].as_str() {
            op if op == broken => fail(4, "busy"),
            "list" => ok(&format!(
                "== Devices ==\n-- iOS 18.5 --\n    dx-template iPhone 16 iOS 18.5 ({KEEP}) (Booted)\n"
            )),
            "listapps" => ok(apps),
            _ => ok(""),
        }
    })
}

fn runner() -> impl Fn(&str) -> Option<String> {
    env(&[
        ("SIMULATOR_DEVICE_TYPE", "iPhone 16"),
        ("SIMULATOR_OS_VERSION", "18.5"),
        ("TEST_SRCDIR", "/base/runfiles"),
        ("TEST_TARGET", "//app:ledger_test"),
        ("XCTESTRUN_RUNNER_PID", "4242"),
    ])
}

fn opened(fake: &Fake) -> File {
    let path = lock_file(&tools(fake), &runner()).unwrap();
    File::options()
        .append(true)
        .create(true)
        .open(path)
        .unwrap()
}

fn cleaned() -> [String; 4] {
    [
        format!("simctl listapps {KEEP}"),
        format!("simctl uninstall {KEEP} dev.example.ledger"),
        format!("simctl uninstall {KEEP} ledger"),
        format!("simctl keychain {KEEP} reset"),
    ]
}

#[test]
fn the_declared_simulator_is_claimed_without_the_apps_and_keychain_of_earlier_tests() {
    let cache = dx_test_scratch::tempdir("claim");
    let lock = opened(&declared(cache.path(), APPS, ""));
    let fake = declared(cache.path(), APPS, "");
    assert_eq!(claim(&tools(&fake), &runner(), Ok(lock)).unwrap(), KEEP);
    let log = fake.log();
    assert_eq!(log[..2], ["simctl list devices", "DARWIN_USER_CACHE_DIR"]);
    assert_eq!(log[2..], cleaned());
}

#[test]
fn a_simulator_in_use_is_left_alone_until_the_process_that_holds_it_dies() {
    let cache = dx_test_scratch::tempdir("claim_held");
    let first = declared(cache.path(), APPS, "");
    let lock = opened(&first);
    let _udid = claim(&tools(&first), &runner(), lock.try_clone()).unwrap();
    let mut holding = KillOnDrop::new(
        Command::new(dx_testing::process_probe())
            .arg("--hold")
            .stdin(lock)
            .spawn()
            .unwrap(),
    );

    let second = declared(cache.path(), APPS, "");
    let busy = claim(&tools(&second), &runner(), Ok(opened(&second))).unwrap_err();
    assert_eq!(
        busy.message,
        format!(
            "simulator {KEEP} is in use by {HOLDER}; one app test at a time runs in it on this machine, so run this test again when that one has ended"
        )
    );
    assert!(!second.log().iter().any(|line| cleaned().contains(line)));
    let smoke = hold(&tools(&second), KEEP, "a smoke test").unwrap_err();
    assert_eq!(smoke, busy);
    let other = hold(&tools(&second), OLD, "a test on another simulator");
    assert!(other.is_ok(), "{other:?}");

    holding.stop().unwrap();
    let after = claim(&tools(&second), &runner(), Ok(opened(&second)));
    assert_eq!(after.unwrap(), KEEP);
}

#[test]
fn a_claim_needs_the_lock_file_of_its_simulator() {
    let cache = dx_test_scratch::tempdir("claim_unlocked");
    let fake = declared(cache.path(), APPS, "");
    let closed = claim(
        &tools(&fake),
        &runner(),
        Err(io::Error::other("not an open file")),
    )
    .unwrap_err();
    assert_eq!(
        closed.message,
        "the test runner opened no simulator lock on descriptor 9: not an open file"
    );
    let _lock = opened(&fake);
    let other = File::create(cache.path().join("other")).unwrap();
    let wrong = claim(&tools(&fake), &runner(), Ok(other)).unwrap_err();
    assert!(
        wrong
            .message
            .starts_with("the test runner opened another file than the simulator lock "),
        "{}",
        wrong.message
    );
    assert!(!fake.log().iter().any(|line| cleaned().contains(line)));
}

#[test]
fn a_claim_fails_when_the_simulator_is_missing_or_cannot_be_cleaned() {
    let failure = lock_file(&tools(&simulator()), &runner()).unwrap_err();
    assert!(
        failure
            .message
            .starts_with("no simulator named \"dx-template iPhone 16 iOS 18.5\""),
        "{}",
        failure.message
    );
    let refused = |apps, broken| {
        let cache = dx_test_scratch::tempdir("claim_unclean");
        let fake = declared(cache.path(), apps, broken);
        claim(&tools(&fake), &runner(), Ok(opened(&fake))).unwrap_err()
    };
    assert_eq!(
        refused("{\n}\n", "").message,
        "xcrun simctl listapps names no application, so the installed apps are unknown"
    );
    let busy = refused(APPS, "uninstall");
    assert_eq!(busy.code, 4);
    assert_eq!(
        busy.message,
        format!("xcrun simctl uninstall {KEEP} dev.example.ledger failed: busy")
    );
    assert_eq!(
        refused(APPS, "keychain").message,
        format!("xcrun simctl keychain {KEEP} reset failed: busy")
    );
}

#[test]
fn a_released_simulator_the_machine_booted_stays_booted() {
    let cache = dx_test_scratch::tempdir("release");
    let fake = declared(cache.path(), APPS, "");
    let used = env(&[("SIMULATOR_UDID", KEEP)]);
    assert_eq!(release(&tools(&fake), &used), Ok(0));
    let log = fake.log();
    assert_eq!(log[..4], cleaned());
    assert_eq!(log[4..], ["DARWIN_USER_CACHE_DIR"]);
    let broken = declared(cache.path(), APPS, "keychain");
    assert_eq!(release(&tools(&broken), &used), Ok(0));
    assert_eq!(
        release(&tools(&fake), &env(&[])).unwrap_err().message,
        "SIMULATOR_UDID names the simulator to release"
    );
}

#[test]
fn a_claim_boots_a_shut_down_simulator_and_the_release_shuts_it_down_once() {
    let cache = dx_test_scratch::tempdir("claim_boot");
    let dir = format!("{}\n", cache.path().display());
    let fake = Fake::new(move |cmd| {
        if cmd.program == GETCONF {
            return ok(&dir);
        }
        match cmd.args[1].as_str() {
            "list" => ok(&format!(
                "== Devices ==\n-- iOS 18.5 --\n    dx-template iPhone 16 iOS 18.5 ({KEEP}) (Shutdown)\n"
            )),
            "listapps" => ok(APPS),
            _ => ok(""),
        }
    });
    let lock = opened(&fake);
    assert_eq!(claim(&tools(&fake), &runner(), Ok(lock)).unwrap(), KEEP);
    let boot = format!("simctl bootstatus {KEEP} -b");
    let log = fake.log();
    let booted = log.iter().position(|line| *line == boot).expect("boot");
    assert_eq!(log[booted + 1..], cleaned());

    let used = env(&[("SIMULATOR_UDID", KEEP)]);
    let shutdown = format!("simctl shutdown {KEEP}");
    assert_eq!(release(&tools(&fake), &used), Ok(0));
    assert_eq!(fake.log().last(), Some(&shutdown));
    assert_eq!(release(&tools(&fake), &used), Ok(0));
    let shutdowns = fake.log().iter().filter(|line| **line == shutdown).count();
    assert_eq!(shutdowns, 1);
}
