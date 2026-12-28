use super::{GIB, Machine, SYSTEM_RC};
use crate::rc::{BazelRcPolicy, choose_sandbox_base, nested_root_dir};
use dx_path::host::Os;
use std::fs;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

fn shm_choice(machine: &Machine, os: Os, ci: bool, free: Option<u64>) -> Option<String> {
    let lines = dx_rc::load_rc(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        true,
        &[],
    );
    choose_sandbox_base(&lines, os, ci, free)
}

#[test]
fn dev_shm_hosts_the_sandbox_only_on_roomy_linux_outside_ci() {
    let machine = Machine::local();
    let shm = Some("/dev/shm".to_owned());
    assert_eq!(shm_choice(&machine, Os::Linux, false, Some(8 * GIB)), shm);
    assert_eq!(
        shm_choice(&machine, Os::Linux, false, Some(8 * GIB - 1)),
        None
    );
    assert_eq!(
        shm_choice(&machine, Os::Linux, false, Some(64 << 20u32)),
        None
    );
    assert_eq!(shm_choice(&machine, Os::Linux, false, None), None);
    assert_eq!(shm_choice(&machine, Os::Linux, true, Some(64 * GIB)), None);
    assert_eq!(shm_choice(&machine, Os::Macos, false, Some(64 * GIB)), None);
    assert_eq!(
        shm_choice(&machine, Os::Windows, false, Some(64 * GIB)),
        None
    );
}

#[test]
fn an_rc_sandbox_base_keeps_dx_from_adding_its_own() {
    for text in [
        "build --sandbox_base=/mnt/fast\n",
        "build --sandbox_base /mnt/fast\n",
        "build:fast --sandbox_base=/mnt/fast\n",
        "common:ci --sandbox_base=/mnt/fast\n",
        "build --experimental_sandbox_base=/mnt/fast\n",
    ] {
        for path in ["/ws/.bazelrc", "/home/u/.bazelrc", SYSTEM_RC] {
            let machine = Machine::local().file(path, text);
            assert_eq!(
                shm_choice(&machine, Os::Linux, false, Some(64 * GIB)),
                None,
                "{path}: {text}"
            );
        }
    }
    let unrelated = Machine::local().file("/ws/.bazelrc", "build --sandbox_debug\n");
    drop(
        shm_choice(&unrelated, Os::Linux, false, Some(64 * GIB))
            .expect("unrelated rc keeps the shm choice"),
    );
}

#[test]
fn a_command_line_sandbox_base_keeps_dx_from_adding_its_own() {
    let mut policy = Machine::local().policy();
    policy.sandbox_base = Some("/dev/shm".to_owned());
    assert_eq!(
        policy.verb_options("test", &[]).last().map(String::as_str),
        Some("--sandbox_base=/dev/shm")
    );
    for user in [
        &["--sandbox_base=/x"][..],
        &["--sandbox_base", "/x"],
        &["--experimental_sandbox_base=/x"],
    ] {
        let tokens: Vec<String> = user.iter().map(|arg| (*arg).to_owned()).collect();
        assert!(
            !policy
                .verb_options("test", &tokens)
                .iter()
                .any(|option| option.starts_with("--sandbox_base")),
            "{tokens:?}"
        );
    }
    assert_eq!(policy.verb_options("query", &[]), Vec::<String>::new());
}

#[cfg(unix)]
const NESTED_RC: &str = "common --enable_platform_specific_config\nbuild:linux --test_env=DX_NESTED_SHARED=/var/tmp/dx-nested\nbuild:macos --test_env=DX_NESTED_SHARED=/var/tmp/dx-nested\nbuild:windows --test_env=DX_NESTED_SHARED=D:/dx-nested\n";

fn nested_options(policy: &BazelRcPolicy, verb: &str, user: &[String]) -> Vec<String> {
    policy
        .verb_options(verb, user)
        .into_iter()
        .filter(|option| option.starts_with("--sandbox_writable_path"))
        .collect()
}

#[cfg(unix)]
#[test]
fn the_test_and_coverage_verbs_get_the_nested_shared_dir_as_a_writable_path() {
    let policy = Machine::local().file("/ws/.bazelrc", NESTED_RC).policy();
    assert_eq!(
        policy.nested_shared,
        Some(PathBuf::from("/var/tmp/dx-nested"))
    );
    for verb in ["test", "coverage"] {
        assert_eq!(
            nested_options(&policy, verb, &[]),
            ["--sandbox_writable_path=/var/tmp/dx-nested"],
            "{verb}"
        );
    }
    for verb in ["build", "run", "query", "info"] {
        assert!(nested_options(&policy, verb, &[]).is_empty(), "{verb}");
    }
}

#[cfg(unix)]
#[test]
fn a_user_or_rc_writable_path_wins_over_the_nested_shared_dir() {
    for (path, text) in [
        ("/ws/.bazelrc", "test --sandbox_writable_path=/x\n"),
        ("/home/u/.bazelrc", "test --sandbox_writable_path=/x\n"),
    ] {
        let policy = Machine::local()
            .file("/ws/.bazelrc", NESTED_RC)
            .file(path, text)
            .policy();
        assert_eq!(policy.nested_shared, None, "{path}");
    }
    let policy = Machine::local().file("/ws/.bazelrc", NESTED_RC).policy();
    for user in [
        vec!["--sandbox_writable_path=/y".to_owned()],
        vec!["--sandbox_writable_path".to_owned(), "/y".to_owned()],
    ] {
        assert!(
            nested_options(&policy, "test", &user).is_empty(),
            "{user:?}"
        );
    }
}

#[test]
fn without_a_nested_shared_test_env_no_writable_path_is_added() {
    let policy = Machine::local().policy();
    assert_eq!(policy.nested_shared, None);
    assert_eq!(nested_options(&policy, "test", &[]), Vec::<String>::new());
}

#[test]
fn only_unix_hosts_get_a_nested_writable_path() {
    let scratch = dx_test_scratch::tempdir("dx-rc-shared-");
    let shared = scratch.path().join("dx-nested");
    let machine = Machine::local().file(
        "/ws/.bazelrc",
        &format!(
            "test {}\n",
            dx_rc::quote(&format!("--test_env=DX_NESTED_SHARED={}", shared.display()))
        ),
    );
    let lines = dx_rc::load_rc(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        true,
        &[],
    );
    for (os, expected) in [
        (Os::Linux, Some(shared.clone())),
        (Os::Macos, Some(shared)),
        (Os::Windows, None),
    ] {
        assert_eq!(nested_root_dir(&lines, os), expected, "{os:?}");
    }
}

#[test]
fn ensure_nested_shared_dir_creates_it_or_drops_the_flag_with_a_warning() {
    let scratch = dx_test_scratch::tempdir("dx-rc-nested-");
    let made = scratch.path().join("a").join("nested");
    let mut policy = BazelRcPolicy {
        nested_shared: Some(made.clone()),
        ..BazelRcPolicy::hermetic()
    };
    policy.ensure_nested_shared_dir();
    assert_eq!(policy.nested_shared, Some(made.clone()));
    assert!(made.is_dir());
    let file = scratch.path().join("file");
    fs::write(&file, "").unwrap();
    let mut blocked = BazelRcPolicy {
        nested_shared: Some(file.join("sub")),
        ..BazelRcPolicy::hermetic()
    };
    blocked.ensure_nested_shared_dir();
    assert_eq!(blocked.nested_shared, None);
}

#[cfg(unix)]
#[test]
fn the_remote_rc_goes_to_the_nested_root_of_every_checkout_outside_ci() {
    let rc = format!("{NESTED_RC}test --sandbox_writable_path=/var/tmp\n");
    let machine = Machine::local().file("/ws/.bazelrc", &rc);
    assert_eq!(
        machine.policy().nested_remote_root,
        Some(PathBuf::from("/var/tmp/dx-nested"))
    );
    assert_eq!(machine.env("CI", "true").policy().nested_remote_root, None);
}
