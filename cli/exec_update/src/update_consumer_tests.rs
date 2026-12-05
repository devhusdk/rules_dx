#[cfg(unix)]
use crate::staged::Scratch;
use dx_plan::args::Command;
use dx_plan::slots::Phase;
use dx_plan::slots::Stop;
use dx_update::backend;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
#[test]
fn stop_of_reports_the_holder_once_then_the_signal() {
    let (mut err, mut events) = (Vec::new(), Vec::new());
    let mut gate = super::SlotGate {
        err: &mut err,
        events: &mut events,
        phase: Phase::new(Command::Update),
        busy: Some("pid 7".to_owned()),
    };
    assert_eq!(super::stop_of(&mut gate, 1), Stop::Busy("pid 7".to_owned()));
    assert_eq!(super::stop_of(&mut gate, 130), Stop::Signal(130));
}

fn cargo_env(repin: &str, repository: &str) -> Vec<(String, String)> {
    backend::cargo_env(repin, repository)
}

#[test]
fn consumer_cargo_env_forces_both_repin_triggers() {
    assert_eq!(
        cargo_env("workspace", "crates"),
        vec![
            ("CARGO_BAZEL_ISOLATED".to_owned(), "true".to_owned()),
            ("CARGO_BAZEL_REPIN".to_owned(), "workspace".to_owned()),
            ("CARGO_BAZEL_REPIN_ONLY".to_owned(), "crates".to_owned()),
            ("REPIN".to_owned(), "workspace".to_owned()),
        ]
    );
}

#[test]
fn consumer_cargo_check_env_sets_no_repin_variable() {
    assert_eq!(
        cargo_env("false", "crates"),
        vec![
            ("CARGO_BAZEL_ISOLATED".to_owned(), "true".to_owned()),
            ("CARGO_BAZEL_DIGEST_CHECK".to_owned(), "1".to_owned()),
        ]
    );
}

#[test]
fn consumer_cargo_check_env_checks_the_lock_digest_but_apply_does_not() {
    let has = |env: Vec<(String, String)>| {
        env.iter().any(|key_row| {
            let (ref key, _) = *key_row;
            key == "CARGO_BAZEL_DIGEST_CHECK"
        })
    };
    assert!(has(cargo_env("false", "crates")));
    assert!(!has(cargo_env("workspace", "crates")));
    assert!(!has(cargo_env("serde", "crates")));
}

#[cfg(unix)]
#[test]
fn scratch_removal_survives_a_read_only_module_cache() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = Scratch::create("readonly").expect("scratch");
    let dir = scratch.0.join("gomodcache/pkg/mod");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("f.go"), "package f\n").expect("file");
    fs::set_permissions(&dir, Permissions::from_mode(0o500)).expect("chmod");
    let path = scratch.0.clone();
    drop(scratch);
    assert!(!path.exists(), "{path:?}");
}
