use super::support::{STREAM_BUDGET, Sink, never, probe_argv, streamed};
use crate::lifecycle::{Exit, StreamGroup, StreamOutcome, run_streamed};
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_testing::{assert_alive_lock_released as assert_released, wait_armed};
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

const HELD_PARENT_ENV: &str = "DX_STREAM_HELD_PARENT_DIR";

fn held_lease(path: &Path) -> File {
    lease::acquire_shared_at(path, Duration::from_secs(10))
        .expect("hold a shared lease")
        .into_file()
}

fn lease_free(path: &Path) -> bool {
    matches!(lease::try_lock_file(path, false), Ok(Some(_)))
}

fn wait_lease_free(path: &Path) {
    dx_test_wait::lock_free(path, Duration::from_secs(20)).unwrap();
}

fn wait_alive(lock: &Path) {
    wait_armed(lock);
    assert!(
        dx_testing::alive_lock_held(lock),
        "probe never took its alive lock"
    );
}

#[test]
fn streamed_held_lock_is_held_while_the_child_runs() {
    let _serial = dx_testing::spawning();
    let scratch = dx_test_scratch::tempdir("dx-stream-held-run");
    let lease = scratch.path().join("lease.lock");
    let alive = scratch.path().join("child.alive");
    let gate = scratch.path().join("child.gate");
    let sink = Sink::default();
    let mut spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--sleep-ms=30000",
            &format!("--gate={}", gate.display()),
            &format!("--alive-lock={}", alive.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    spec.held = vec![held_lease(&lease)];
    let run = thread::spawn(move || run_streamed(spec, STREAM_BUDGET, &never));
    wait_alive(&alive);
    assert!(
        !lease_free(&lease),
        "the lease must be held while the child runs"
    );
    fs::write(&gate, b"").expect("open the child gate");
    assert_eq!(
        run.join().expect("run thread").expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert!(lease_free(&lease), "the lease is free");
}

#[cfg(unix)]
#[test]
fn streamed_held_lock_outlives_parent_in_descendant() {
    let _serial = dx_testing::spawning();
    let scratch = dx_test_scratch::tempdir("dx-stream-held-descendant");
    let lease = scratch.path().join("lease.lock");
    let alive = scratch.path().join("descendant.alive");
    let gate = scratch.path().join("descendant.gate");
    let sink = Sink::default();
    let mut spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-gate={}", gate.display()),
            &format!("--descendant-alive-lock={}", alive.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    spec.held = vec![held_lease(&lease)];
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert!(
        dx_testing::alive_lock_held(&alive),
        "the descendant outlives the run"
    );
    assert!(
        !lease_free(&lease),
        "the descendant keeps the lease after the run returns"
    );
    fs::write(&gate, b"").expect("open the descendant gate");
    assert_released(&alive);
    wait_lease_free(&lease);
}

#[cfg(unix)]
#[test]
fn streamed_sibling_spawn_does_not_inherit_held() {
    let _serial = dx_testing::spawning();
    let scratch = dx_test_scratch::tempdir("dx-stream-held-sibling");
    let lease = scratch.path().join("lease.lock");
    let child_alive = scratch.path().join("child.alive");
    let sibling_alive = scratch.path().join("sibling.alive");
    let child_gate = scratch.path().join("child.gate");
    let sibling_gate = scratch.path().join("sibling.gate");
    let held_sink = Sink::default();
    let mut held_spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--sleep-ms=30000",
            &format!("--gate={}", child_gate.display()),
            &format!("--alive-lock={}", child_alive.display()),
        ]),
        &held_sink,
        StreamGroup::Owned,
    );
    held_spec.held = vec![held_lease(&lease)];
    let held_run = thread::spawn(move || run_streamed(held_spec, STREAM_BUDGET, &never));
    wait_alive(&child_alive);
    let sibling_sink = Sink::default();
    let sibling = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", sibling_alive.display()),
            &format!("--descendant-gate={}", sibling_gate.display()),
        ]),
        &sibling_sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(sibling, STREAM_BUDGET, &never).expect("sibling runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    fs::write(&child_gate, b"").expect("open the child gate");
    assert_eq!(
        held_run.join().expect("run thread").expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert!(lease_free(&lease), "the lease is free");
    assert!(
        dx_testing::alive_lock_held(&sibling_alive),
        "the lease came free only because the sibling's descendant died"
    );
    fs::write(&sibling_gate, b"").expect("open the sibling gate");
    assert_released(&sibling_alive);
}

#[cfg(unix)]
#[test]
fn streamed_without_held_is_unchanged() {
    let _serial = dx_testing::spawning();
    let scratch = dx_test_scratch::tempdir("dx-stream-unheld");
    let lease = scratch.path().join("lease.lock");
    let alive = scratch.path().join("descendant.alive");
    let gate = scratch.path().join("descendant.gate");
    let parent_lock = held_lease(&lease);
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", alive.display()),
            &format!("--descendant-gate={}", gate.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    drop(parent_lock);
    assert!(lease_free(&lease), "the lease is free");
    assert!(
        dx_testing::alive_lock_held(&alive),
        "a descendant must not inherit a lock the caller did not hand over"
    );
    fs::write(&gate, b"").expect("open the descendant gate");
    assert_released(&alive);
}

#[test]
fn streamed_held_parent_main() {
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let Some(dir) = env::var_os(HELD_PARENT_ENV).map(PathBuf::from) else {
        return;
    };
    // LCOV_EXCL_START - reason: the probe runs as a child of the held-lease test, issue: 8104
    let alive = dir.join("alive.lock");
    let alive_flag = if cfg!(unix) {
        format!("--descendant-alive-lock={}", alive.display())
    } else {
        format!("--alive-lock={}", alive.display())
    };
    let gate_flag = format!("--gate={}", dir.join("stop").display());
    let descendant_gate_flag = format!("--descendant-gate={}", dir.join("stop").display());
    let flags: Vec<&str> = if cfg!(unix) {
        vec![
            "--sleep-ms=30000",
            &gate_flag,
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            &descendant_gate_flag,
            &alive_flag,
        ]
    } else {
        vec!["--sleep-ms=30000", &alive_flag]
    };
    let sink = Sink::default();
    let mut spec = streamed(
        scratch.path(),
        probe_argv(&flags),
        &sink,
        StreamGroup::Owned,
    );
    spec.held = vec![held_lease(&dir.join("lease.lock"))];
    drop(run_streamed(spec, STREAM_BUDGET, &never));
    // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
}

fn crash_held_parent(prefix: &str) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let scratch = dx_test_scratch::tempdir(prefix);
    let mut parent = Command::new(env::current_exe().expect("test binary"))
        .arg("lifecycle::lifecycle_tests::held_lock::streamed_held_parent_main")
        .arg("--exact")
        .env(HELD_PARENT_ENV, scratch.path())
        .stdin(Stdio::null())
        .spawn()
        .expect("spawn the held parent");
    let alive = scratch.path().join("alive.lock");
    wait_alive(&alive);
    parent.kill().expect("crash the held parent");
    drop(parent.wait());
    let lease = scratch.path().join("lease.lock");
    (scratch, lease, alive)
}

#[cfg(unix)]
#[test]
fn streamed_held_lock_survives_parent_crash() {
    let _fork = dx_testing::forking();
    let (scratch, lease, alive) = crash_held_parent("dx-stream-held-crash");
    assert!(
        !lease_free(&lease),
        "the running descendant keeps the lease after its parent dies"
    );
    assert!(dx_testing::alive_lock_held(&alive));
    fs::write(scratch.path().join("stop"), b"").expect("open the descendant gate");
    assert_released(&alive);
    wait_lease_free(&lease);
}

#[cfg(windows)]
#[test]
fn streamed_held_tree_dies_with_parent_crash() {
    let _fork = dx_testing::forking();
    let (_scratch, lease, alive) = crash_held_parent("dx-stream-held-crash");
    assert_released(&alive);
    wait_lease_free(&lease);
}
