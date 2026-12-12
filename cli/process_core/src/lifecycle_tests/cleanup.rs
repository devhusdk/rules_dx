#[cfg(unix)]
use super::support::blocked;
use super::support::{
    INTERACTIVE, assert_cut_short, controlled_spec, finished, lock_and_marker, probe_argv,
};
#[cfg(unix)]
use crate::lifecycle::CleanupBudget;
#[cfg(windows)]
use crate::lifecycle::Exit;
use crate::lifecycle::{
    CapturePolicy, ChildOutcome, Descendants, ProcessTree, SpawnSpec, run, run_command_until,
    run_within, run_within_until,
};
use core::time::Duration;
use dx_testing::{assert_alive_lock_released as assert_released, assert_still_held, wait_armed};
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn timeout_ends_a_sleeping_child() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let spec = controlled_spec(
        scratch.path(),
        probe_argv(&["--sleep-ms=30000"]),
        Duration::from_millis(200),
    );
    assert_eq!(
        run(&spec).expect("timeout is an outcome"),
        ChildOutcome::TimedOut
    );
}

fn probe_command(flags: &[String]) -> Command {
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command
        .args(flags)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[test]
fn a_process_tree_kill_ends_the_descendants() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-tree");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let mut tree = ProcessTree::spawn(
        &mut probe_command(&[
            "--spawn-descendant".to_owned(),
            "--descendant-sleep-ms=30000".to_owned(),
            format!("--descendant-alive-lock={}", lock.display()),
            format!("--descendant-marker={}", marker.display()),
        ]),
        Descendants::Detachable,
    )
    .expect("spawn");
    wait_armed(&lock);
    assert_eq!(tree.wait_within(Duration::ZERO), None);
    tree.kill();
    assert_cut_short(&lock, &marker);
}

#[test]
fn a_process_tree_reports_how_its_child_ended() {
    let _fork = dx_testing::forking();
    let mut tree = ProcessTree::spawn(
        &mut probe_command(&["--stdout-text=hi".to_owned(), "--exit-code=3".to_owned()]),
        Descendants::Detachable,
    )
    .expect("spawn");
    let mut stdout = String::new();
    let _: usize = tree
        .take_stdout()
        .expect("piped stdout")
        .read_to_string(&mut stdout)
        .expect("read stdout");
    assert!(tree.take_stderr().is_some());
    let status = tree
        .wait_within(Duration::from_secs(60))
        .expect("the probe exits");
    assert_eq!((status.code(), stdout.as_str()), (Some(3i32), "hi"));
}

#[test]
fn a_stop_probe_ends_a_blocked_child_before_its_deadline() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-stop-probe");
    let (lock, marker) = lock_and_marker(scratch.path(), "child");
    let spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            "--sleep-ms=30000",
            &format!("--alive-lock={}", lock.display()),
            &format!("--marker={}", marker.display()),
        ]),
        Duration::from_secs(3600),
    );
    assert_eq!(
        run_within_until(&spec, INTERACTIVE, &|| lock.exists().then_some(15i32))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn a_stop_probe_bounds_a_descendant_holding_stdout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-stop-descendant");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-sleep-ms=30000",
            "--descendant-stdout-bytes=1048576",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        Duration::from_secs(3600),
    );
    assert_eq!(
        run_within_until(&spec, INTERACTIVE, &|| lock.exists().then_some(15i32))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn a_tight_budget_bounds_a_descendant_holding_stdout_after_exit() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-tight-descendant");
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let mut spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            "--stdout-text=//pkg:one",
            "--detached-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        Duration::from_secs(3600),
    );
    spec.descendants = Descendants::Detachable;
    assert_eq!(
        run_within_until(&spec, INTERACTIVE, &|| lock.exists().then_some(15i32))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
    assert_cut_short(&lock, &marker);
}

#[cfg(unix)]
#[test]
fn timeout_kills_a_group_whose_leader_exits_on_term() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-term-group");
    let pidfile = scratch.path().join("child.pid");
    let script = format!(
        "sh -c 'trap \"\" TERM; echo $$ > {pid}; {block}' & wait",
        pid = pidfile.display(),
        block = blocked(scratch.path()),
    );
    let spec = controlled_spec(
        scratch.path(),
        vec!["sh".into(), "-c".into(), script.into()],
        Duration::from_secs(3600),
    );
    assert_eq!(
        run_within_until(&spec, INTERACTIVE, &|| pidfile.exists().then_some(15i32))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
    let pid: u32 = fs::read_to_string(&pidfile)
        .expect("the descendant recorded its pid")
        .trim()
        .parse()
        .expect("a pid");
    dx_test_wait::pid_gone(pid, Duration::from_secs(10)).unwrap();
}

fn daemon_probe(cwd: &Path, lock: &Path, sleep_ms: u32, descendants: Descendants) -> SpawnSpec {
    let mut spec = controlled_spec(
        cwd,
        probe_argv(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!(
                "--descendant-gate={}",
                cwd.join("descendant.gate").display()
            ),
            &format!("--sleep-ms={sleep_ms}"),
        ]),
        Duration::from_millis(300),
    );
    spec.descendants = descendants;
    spec
}

#[test]
fn a_detachable_run_leaves_a_detached_server_running() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-detachable");
    let lock = scratch.path().join("server.alive");
    let mut spec = daemon_probe(scratch.path(), &lock, 30000, Descendants::Detachable);
    spec.timeout = Duration::from_secs(3600);
    assert_eq!(
        run_within_until(&spec, INTERACTIVE, &|| lock.exists().then_some(15i32))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
    assert_still_held(&lock);
    fs::write(scratch.path().join("descendant.gate"), b"").expect("open the descendant gate");
    assert_released(&lock);
}

#[test]
fn a_detachable_run_reaps_an_attached_descendant() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-detachable-attached");
    let lock = scratch.path().join("descendant.alive");
    let mut spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
        ]),
        Duration::from_secs(3600),
    );
    spec.descendants = Descendants::Detachable;
    assert_eq!(
        run_within_until(&spec, INTERACTIVE, &|| lock.exists().then_some(15i32))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
    assert_released(&lock);
}

#[cfg(windows)]
#[test]
fn a_detachable_run_reaps_a_client_but_keeps_its_detached_server() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-detachable-chain");
    let lock = scratch.path().join("server.alive");
    let mut spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            &format!("--nested-server-lock={}", lock.display()),
            "--sleep-ms=30000",
        ]),
        Duration::from_secs(3600),
    );
    spec.descendants = Descendants::Detachable;
    assert_eq!(
        run_within_until(&spec, INTERACTIVE, &|| lock.exists().then_some(15))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
    assert_still_held(&lock);
}

#[cfg(windows)]
#[test]
fn an_owned_run_kills_a_detached_server() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-owned-server");
    let lock = scratch.path().join("server.alive");
    let spec = daemon_probe(scratch.path(), &lock, 0, Descendants::Owned);
    let outcome = run_within(&spec, INTERACTIVE).expect("probe runs");
    assert!(
        matches!(
            outcome,
            ChildOutcome::Finished {
                exit: Exit::Code(0),
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_released(&lock);
}

#[test]
fn an_owned_run_ends_an_attached_descendant_after_a_clean_exit() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-owned-attached");
    let lock = scratch.path().join("descendant.alive");
    let mut spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
        ]),
        Duration::from_secs(10),
    );
    spec.descendants = Descendants::Owned;
    let (exit, _, _) = finished(
        run_within(&spec, INTERACTIVE).expect("probe runs"),
        "the probe must finish",
    );
    assert_eq!(exit.code(), Some(0i32));
    assert_released(&lock);
}

#[test]
fn a_stop_probe_ends_a_prepared_command_before_its_deadline() {
    let _fork = dx_testing::forking();
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command.arg("--sleep-ms=30000");
    let outcome = run_command_until(
        &mut command,
        &CapturePolicy { max_bytes: 1024 },
        Duration::from_secs(3600),
        Descendants::Owned,
        INTERACTIVE,
        &|| Some(15i32),
    )
    .expect("stop is an outcome");
    assert_eq!(outcome, ChildOutcome::TimedOut);
}

#[cfg(unix)]
#[test]
fn a_child_that_ignores_term_is_killed_after_the_graceful_wait() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let ready = scratch.path().join("trap.ready");
    let script = format!(
        "trap '' TERM; : > \"{}\"; {}",
        ready.display(),
        blocked(scratch.path())
    );
    let spec = controlled_spec(
        scratch.path(),
        vec!["/bin/sh".into(), "-c".into(), script.into()],
        Duration::from_secs(3600),
    );
    let budget = CleanupBudget {
        graceful: Duration::from_millis(200),
        forced: Duration::from_secs(5),
        drain: Duration::from_secs(5),
    };
    assert_eq!(
        run_within_until(&spec, budget, &|| ready.exists().then_some(15i32))
            .expect("stop is an outcome"),
        ChildOutcome::TimedOut
    );
}

#[test]
fn output_past_the_limit_stops_a_child_that_keeps_running() {
    let _serial = dx_testing::spawning();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let (lock, marker) = lock_and_marker(scratch.path(), "child");
    let mut spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            "--stdout-bytes=64",
            "--sleep-ms=60000",
            &format!("--alive-lock={}", lock.display()),
            &format!("--marker={}", marker.display()),
        ]),
        Duration::from_secs(3600),
    );
    spec.capture = CapturePolicy { max_bytes: 16 };
    assert_eq!(
        run(&spec).expect("oversize is an outcome"),
        ChildOutcome::OutputTooLarge { limit: 16 }
    );
    assert_cut_short(&lock, &marker);
}
