use super::*;
use core::sync::atomic::AtomicUsize;
use dx_atomic_fs::lease;
#[cfg(unix)]
use dx_os_sys::errno;
#[cfg(target_os = "linux")]
use dx_os_sys::process::own_group;
use dx_testing::{assert_alive_lock_released as assert_released, assert_still_held, wait_armed};
use std::env;
use std::fs;
use std::io::Read as _;
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::sync::MutexGuard;

const INTERACTIVE: CleanupBudget = CleanupBudget {
    graceful: Duration::from_millis(100),
    forced: Duration::from_millis(100),
    drain: Duration::from_millis(100),
};

const STREAM_BUDGET: CleanupBudget = CleanupBudget {
    graceful: Duration::from_millis(300),
    forced: Duration::from_millis(300),
    drain: Duration::from_millis(400),
};

const HELD_PARENT_ENV: &str = "DX_STREAM_HELD_PARENT_DIR";

const FAKE_TREE: Tree = Tree {
    alive: fake_alive,
    send: fake_send,
    kill: fake_kill,
};

static FAKE_ALIVE: AtomicUsize = AtomicUsize::new(0);
static FAKE_SENT: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl io::Write for Sink {
    fn by_ref(&mut self) -> &mut Self
    where
        Self: Sized,
    {
        self
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_poisoned| io::Error::other("sink lock"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write(buf).map(drop)
    }

    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> io::Result<()> {
        self.write_all(args.to_string().as_bytes())
    }

    fn write_vectored(&mut self, bufs: &[io::IoSlice<'_>]) -> io::Result<usize> {
        let mut written = 0usize;
        for buf in bufs {
            written = written.saturating_add(self.write(buf)?);
        }
        Ok(written)
    }
}

impl Sink {
    fn bytes(&self) -> Vec<u8> {
        self.0.lock().expect("sink lock").clone()
    }
}

#[cfg(unix)]
struct Probe(Child);

#[cfg(unix)]
impl Drop for Probe {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

struct FlakyPipe {
    reads: u8,
}

impl io::Read for FlakyPipe {
    fn by_ref(&mut self) -> &mut Self
    where
        Self: Sized,
    {
        self
    }

    fn bytes(self) -> io::Bytes<Self>
    where
        Self: Sized,
    {
        panic!("the flaky pipe is read through `read` only")
    }

    fn chain<R>(self, _next: R) -> io::Chain<Self, R>
    where
        R: io::Read,
        Self: Sized,
    {
        panic!("the flaky pipe is read through `read` only")
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads = self.reads.saturating_add(1);
        match self.reads {
            1 => Err(io::ErrorKind::Interrupted.into()),
            2 => {
                buf[..2].copy_from_slice(b"ok");
                Ok(2)
            }
            _ => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> io::Result<()> {
        let count = self.read(buf)?;
        if count == buf.len() {
            Ok(())
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }

    fn read_to_end(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        let mut chunk = [0u8; 16];
        let count = self.read(&mut chunk)?;
        buf.extend(chunk.iter().take(count));
        Ok(count)
    }

    fn read_to_string(&mut self, buf: &mut String) -> io::Result<usize> {
        let mut bytes = Vec::new();
        let count = self.read_to_end(&mut bytes)?;
        buf.push_str(&String::from_utf8(bytes).map_err(io::Error::other)?);
        Ok(count)
    }

    fn read_vectored(&mut self, bufs: &mut [io::IoSliceMut<'_>]) -> io::Result<usize> {
        bufs.iter_mut()
            .find(|buf| !buf.is_empty())
            .map_or(Ok(0), |buf| self.read(buf))
    }

    fn take(self, _limit: u64) -> io::Take<Self>
    where
        Self: Sized,
    {
        panic!("the flaky pipe is read through `read` only")
    }
}

fn probe_argv(flags: &[&str]) -> Vec<OsString> {
    let mut argv = vec![dx_testing::process_probe().into_os_string()];
    argv.extend(flags.iter().map(OsString::from));
    argv
}

fn controlled_spec(cwd: &Path, argv: Vec<OsString>, timeout: Duration) -> SpawnSpec {
    SpawnSpec {
        argv,
        cwd: cwd.to_path_buf(),
        env: EnvPolicy::Controlled { vars: Vec::new() },
        capture: CapturePolicy {
            max_bytes: 1024 * 1024,
        },
        timeout,
        descendants: Descendants::Owned,
    }
}

fn finished(outcome: ChildOutcome, expectation: &str) -> (Exit, Vec<u8>, Vec<u8>) {
    match outcome {
        ChildOutcome::Finished {
            exit,
            stderr,
            stdout,
        } => (exit, stdout, stderr),
        // LCOV_EXCL_START - reason: failure-only arm or message, never evaluated when the test passes, issue: 8104
        ChildOutcome::TimedOut => panic!("{expectation}, got a timeout"),
        ChildOutcome::OutputTooLarge { limit } => {
            panic!("{expectation}, got output past {limit} bytes")
        } // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    }
}

fn ambient_probe_env() -> Vec<(OsString, OsString)> {
    vec![(OsString::from("DX_LIFECYCLE_PROBE"), OsString::from("kept"))]
}

#[test]
fn controlled_launch_delivers_only_the_declared_environment() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = SpawnSpec {
        argv: probe_argv(&[
            "--require-env=DX_LIFECYCLE_PROBE=kept",
            "--forbid-env=TEST_SRCDIR",
        ]),
        cwd: scratch.path().to_path_buf(),
        env: EnvPolicy::Controlled {
            vars: ambient_probe_env(),
        },
        capture: CapturePolicy {
            max_bytes: 0x1_0000,
        },
        timeout: Duration::from_secs(10),
        descendants: Descendants::Owned,
    };
    let (exit, _, _) = finished(
        run(&spec).expect("probe runs"),
        "controlled probe must exit zero",
    );
    assert_eq!(exit.code(), Some(0i32));
}

#[test]
fn inherited_launch_keeps_the_parent_environment() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = SpawnSpec {
        argv: probe_argv(&["--require-env=TEST_SRCDIR"]),
        cwd: scratch.path().to_path_buf(),
        env: EnvPolicy::Inherited { extra: Vec::new() },
        capture: CapturePolicy {
            max_bytes: 0x1_0000,
        },
        timeout: Duration::from_secs(10),
        descendants: Descendants::Owned,
    };
    let (exit, _, _) = finished(
        run(&spec).expect("probe runs"),
        "inherited probe must see TEST_SRCDIR",
    );
    assert_eq!(exit.code(), Some(0i32));
}

#[test]
fn inherited_launch_forwards_extra_entries() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = SpawnSpec {
        argv: probe_argv(&["--require-env=DX_LIFECYCLE_PROBE=kept"]),
        cwd: scratch.path().to_path_buf(),
        env: EnvPolicy::Inherited {
            extra: ambient_probe_env(),
        },
        capture: CapturePolicy {
            max_bytes: 0x1_0000,
        },
        timeout: Duration::from_secs(10),
        descendants: Descendants::Owned,
    };
    let (exit, _, _) = finished(
        run(&spec).expect("probe runs"),
        "extra entry must reach the child",
    );
    assert_eq!(exit.code(), Some(0i32));
}

#[test]
fn exit_code_and_both_streams_round_trip() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = controlled_spec(
        scratch.path(),
        probe_argv(&[
            "--stdout-text=out:",
            "--stdout-bytes=2",
            "--stderr-text=err:",
            "--stderr-bytes=1",
            "--exit-code=5",
        ]),
        Duration::from_secs(10),
    );
    let (exit, stdout, stderr) = finished(
        run(&spec).expect("probe runs"),
        "probe must finish with code 5",
    );
    assert_eq!(exit.code(), Some(5i32));
    assert_eq!(stdout, b"out:\0\0");
    assert_eq!(stderr, b"err:\0");
}

#[test]
fn signal_exit_is_distinct_from_an_exit_code() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let first = controlled_spec(
        scratch.path(),
        probe_argv(&["--exit-code=3"]),
        Duration::from_secs(10),
    );
    let (exit, _, _) = finished(run(&first).expect("probe runs"), "probe must exit 3");
    assert_eq!(exit, Exit::Code(3));
    assert_eq!(Exit::Code(0).code(), Some(0i32));
    assert_eq!(Exit::Signal(15).code(), None);
    assert_eq!(exit_from(Some(1i32), Some(9i32)), Exit::Code(1));
    assert_eq!(exit_from(None, Some(9i32)), Exit::Signal(9));
    assert_eq!(exit_from(None, None), Exit::Signal(0));
}

#[test]
fn a_terminal_group_child_ended_by_a_stop_signal_is_a_stop() {
    for signo in STOP_SIGNALS {
        assert_eq!(group_stop(true, Some(Exit::Signal(signo))), Some(signo));
        assert_eq!(group_stop(false, Some(Exit::Signal(signo))), None);
    }
    assert_eq!(group_stop(true, Some(Exit::Signal(9))), None);
    assert_eq!(group_stop(true, Some(Exit::Signal(0))), None);
    assert_eq!(group_stop(true, Some(Exit::Code(130))), None);
    assert_eq!(group_stop(true, None), None);
}

#[test]
fn polling_a_running_child_gives_up_at_the_deadline() {
    let _fork = dx_testing::forking();
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command.arg("--sleep-ms=30000");
    let mut owned = backend::spawn_owned(&mut command, Descendants::Owned).expect("probe spawns");
    assert!(poll_exit(&mut owned, Instant::now()).is_none());
    backend::terminate_forced(&owned);
    assert!(poll_exit(&mut owned, Instant::now() + Duration::from_secs(10)).is_some());
}

#[cfg(unix)]
#[test]
fn a_signaled_child_reports_its_signal() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = controlled_spec(
        scratch.path(),
        probe_argv(&["--raise-signal=15"]),
        Duration::from_secs(10),
    );
    let (exit, _, _) = finished(
        run(&spec).expect("probe runs"),
        "raised signal must surface",
    );
    assert_eq!(exit, Exit::Signal(15));
}

#[test]
fn an_unbounded_timeout_does_not_overflow_the_deadline() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = controlled_spec(scratch.path(), probe_argv(&[]), Duration::MAX);
    let (exit, _, _) = finished(
        run(&spec).expect("a huge timeout is still a run"),
        "unexpected outcome",
    );
    assert_eq!(exit.code(), Some(0i32));
}

#[test]
fn a_huge_cleanup_budget_does_not_overflow() {
    let huge = CleanupBudget {
        graceful: Duration::MAX,
        forced: Duration::MAX,
        drain: Duration::MAX,
    };
    assert_eq!(huge.total(), Duration::MAX);
}

#[track_caller]
fn assert_cut_short(lock: &Path, marker: &Path) {
    assert_released(lock);
    assert!(
        !marker.exists(),
        "the probe ran to its end instead of being stopped: {}",
        marker.display()
    );
}

fn lock_and_marker(dir: &Path, name: &str) -> (PathBuf, PathBuf) {
    (
        dir.join(format!("{name}.alive")),
        dir.join(format!("{name}.finished")),
    )
}

#[test]
fn timeout_ends_a_sleeping_child() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-tree").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-stop-probe").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-stop-descendant").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-tight-descendant").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-term-group").unwrap();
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

#[cfg(unix)]
fn blocked(dir: &Path) -> String {
    format!(
        "mkfifo \"{0}\" && read -r line < \"{0}\"",
        dir.join("blocked.fifo").display()
    )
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-detachable").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-detachable-attached").unwrap();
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
fn attached_targets_is_none_without_a_console() {
    assert_eq!(attached_targets(1, Some(&[2, 3]), &[]), None);
}

#[cfg(windows)]
#[test]
fn attached_targets_is_none_without_a_member_list() {
    assert_eq!(attached_targets(1, None, &[2, 3]), None);
}

#[cfg(windows)]
#[test]
fn attached_targets_never_includes_dx() {
    assert_eq!(attached_targets(1, Some(&[1, 2]), &[1, 2]), Some(vec![2]));
}

#[cfg(windows)]
#[test]
fn attached_targets_skips_members_outside_the_console() {
    assert_eq!(attached_targets(1, Some(&[2, 9]), &[1, 2]), Some(vec![2]));
}

#[cfg(windows)]
#[test]
fn attached_targets_is_the_intersection_in_any_order() {
    assert_eq!(
        attached_targets(1, Some(&[5, 4, 3]), &[3, 9, 5]),
        Some(vec![5, 3])
    );
}

#[cfg(windows)]
#[test]
fn a_detachable_run_reaps_a_client_but_keeps_its_detached_server() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-detachable-chain").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-owned-server").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-owned-attached").unwrap();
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
fn a_tight_budget_drains_large_output_concurrently() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let mut spec = controlled_spec(
        scratch.path(),
        probe_argv(&["--stdout-bytes=1048576"]),
        Duration::from_secs(5),
    );
    spec.capture = CapturePolicy { max_bytes: 4096 };
    assert_eq!(
        run_within(&spec, INTERACTIVE).expect("oversize is an outcome"),
        ChildOutcome::OutputTooLarge { limit: 4096 }
    );
}

#[test]
fn large_output_drains_without_a_timeout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = controlled_spec(
        scratch.path(),
        probe_argv(&["--stdout-bytes=1048576"]),
        Duration::from_secs(15),
    );
    let (exit, stdout, stderr) = finished(
        run(&spec).expect("large output drains"),
        "megabyte must drain",
    );
    assert_eq!(exit.code(), Some(0i32));
    assert_eq!(stdout, vec![0u8; 0x10_0000]);
    assert_eq!(stderr, Vec::<u8>::new());
}

#[test]
fn output_past_the_caller_limit_reports_the_limit() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let mut spec = controlled_spec(
        scratch.path(),
        probe_argv(&["--stdout-bytes=17"]),
        Duration::from_secs(10),
    );
    spec.capture = CapturePolicy { max_bytes: 16 };
    assert_eq!(
        run(&spec).expect("oversize is an outcome"),
        ChildOutcome::OutputTooLarge { limit: 16 }
    );
}

#[test]
fn empty_argv_is_rejected_before_spawning() {
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let mut spec = controlled_spec(scratch.path(), Vec::new(), Duration::from_secs(10));
    spec.capture = CapturePolicy { max_bytes: 16 };
    let err = run(&spec).expect_err("empty argv");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_missing_binary_is_an_io_error() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let spec = controlled_spec(
        scratch.path(),
        vec![OsString::from("/nonexistent-dx-tool-9f2c1d")],
        Duration::from_secs(10),
    );
    let _unused: io::Error = run(&spec).expect_err("a missing binary fails");
}

fn streamed(cwd: &Path, argv: Vec<OsString>, sink: &Sink, group: StreamGroup) -> StreamSpec {
    StreamSpec {
        argv,
        cwd: cwd.to_path_buf(),
        env: EnvPolicy::Inherited { extra: Vec::new() },
        stdin: StreamStdin::Inherit,
        stdout: StreamOutput::Forward(Box::new(sink.clone())),
        stderr: StreamOutput::Inherit,
        group,
        held: Vec::new(),
    }
}

fn streamed_both(
    cwd: &Path,
    argv: Vec<OsString>,
    out: &Sink,
    err: &Sink,
    group: StreamGroup,
) -> StreamSpec {
    let mut spec = streamed(cwd, argv, out, group);
    spec.stderr = StreamOutput::Forward(Box::new(err.clone()));
    spec
}

fn never() -> Option<i32> {
    None
}

fn stop_when_armed(lock: &Path, signal: i32) -> impl Fn() -> Option<i32> {
    let owned_lock = lock.to_path_buf();
    move || owned_lock.exists().then_some(signal)
}

fn withdraw_when_armed(lock: &Path) -> impl Fn() -> bool {
    let owned_lock = lock.to_path_buf();
    move || owned_lock.exists()
}

fn stop_once_exited(lock: &Path, marker: &Path, signal: i32) -> impl Fn() -> Option<i32> {
    let (owned_lock, owned_marker) = (lock.to_path_buf(), marker.to_path_buf());
    move || (owned_marker.exists() && !dx_testing::alive_lock_held(&owned_lock)).then_some(signal)
}

#[test]
fn streamed_exit_code_and_stdout_reach_the_caller() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    for group in [StreamGroup::Owned, StreamGroup::Terminal] {
        let sink = Sink::default();
        let spec = streamed(
            scratch.path(),
            probe_argv(&["--stdout-text=hello", "--exit-code=3"]),
            &sink,
            group,
        );
        assert_eq!(
            run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
            StreamOutcome::Exited(Exit::Code(3))
        );
        assert_eq!(sink.bytes(), b"hello");
    }
}

#[test]
fn a_streamed_command_reports_its_exit_code_and_applies_env_edits() {
    let _fork = dx_testing::forking();
    let probe = dx_testing::process_probe();
    let code = |command: &mut Command| run_command_streamed(command).expect("probe runs");
    assert_eq!(
        code(Command::new(&probe).arg("--exit-code=3")),
        Exit::Code(3i32)
    );
    assert_eq!(
        code(
            Command::new(&probe)
                .env("DX_STREAMED_COMMAND_PROBE", "kept")
                .arg("--require-env=DX_STREAMED_COMMAND_PROBE=kept")
        ),
        Exit::Code(0i32)
    );
    assert_eq!(
        code(
            Command::new(&probe)
                .env_remove("PATH")
                .arg("--forbid-env=PATH")
        ),
        Exit::Code(0i32)
    );
}

#[test]
fn streamed_large_output_is_copied_completely() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&["--stdout-bytes=4194304"]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, CleanupBudget::STANDARD, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_eq!(sink.bytes().len(), 0x40_0000);
}

#[test]
fn streamed_controlled_env_delivers_only_the_declared_entries() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let mut spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--require-env=DX_LIFECYCLE_PROBE=kept",
            "--forbid-env=TEST_SRCDIR",
        ]),
        &sink,
        StreamGroup::Owned,
    );
    spec.env = EnvPolicy::Controlled {
        vars: ambient_probe_env(),
    };
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
}

#[cfg(unix)]
#[test]
fn streamed_signal_exit_is_reported() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&["--raise-signal=15"]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Signal(15))
    );
}

fn settle_after_skipped_launch(scratch: &Path) {
    let done = scratch.join("sentinel.finished");
    let sink = Sink::default();
    let spec = streamed(
        scratch,
        probe_argv(&[&format!("--marker={}", done.display())]),
        &sink,
        StreamGroup::Owned,
    );
    let _: StreamOutcome = run_streamed(spec, STREAM_BUDGET, &never).expect("sentinel runs");
    assert!(done.exists(), "the sentinel probe never finished");
}

#[test]
fn streamed_stop_before_launch_never_spawns() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-before").unwrap();
    let marker = scratch.path().join("child.finished");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[&format!("--marker={}", marker.display())]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &|| Some(2i32)).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    settle_after_skipped_launch(scratch.path());
    assert!(!marker.exists(), "a stopped run launched its child");
}

#[test]
fn streamed_empty_argv_is_rejected() {
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let spec = streamed(scratch.path(), Vec::new(), &sink, StreamGroup::Owned);
    let err = run_streamed(spec, STREAM_BUDGET, &never).expect_err("empty argv");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn streamed_stop_kills_an_owned_tree_that_ignores_it() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-blocked").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let stop = stop_when_armed(&lock, 15);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 15i32 }
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_drain_is_bounded_when_a_descendant_keeps_stdout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--stdout-text=first",
            "--detached-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
    assert_eq!(sink.bytes(), b"first");
}

#[test]
fn streamed_stderr_reaches_its_own_sink() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    for group in [StreamGroup::Owned, StreamGroup::Terminal] {
        let out = Sink::default();
        let err = Sink::default();
        let spec = streamed_both(
            scratch.path(),
            probe_argv(&[
                "--stdout-text=to-out",
                "--stderr-text=to-err",
                "--stderr-bytes=1048576",
                "--exit-code=4",
            ]),
            &out,
            &err,
            group,
        );
        assert_eq!(
            run_streamed(spec, CleanupBudget::STANDARD, &never).expect("probe runs"),
            StreamOutcome::Exited(Exit::Code(4))
        );
        assert_eq!(out.bytes(), b"to-out");
        let err_bytes = err.bytes();
        assert!(
            err_bytes.starts_with(b"to-err"),
            "{:?}",
            // LCOV_EXCL_START - reason: failure-only arm or message, never evaluated when the test passes, issue: 8104
            &err_bytes[..err_bytes.len().min(16)] // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
        );
        assert_eq!(err_bytes.len(), b"to-err".len() + 0x10_0000);
    }
}

#[test]
fn streamed_stop_with_both_streams_forwarded_kills_the_owned_tree() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-both").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let out = Sink::default();
    let err = Sink::default();
    let spec = streamed_both(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &out,
        &err,
        StreamGroup::Owned,
    );
    let stop = stop_when_armed(&lock, 15);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 15i32 }
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_drain_is_bounded_when_a_descendant_keeps_stderr() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let out = Sink::default();
    let err = Sink::default();
    let mut spec = streamed_both(
        scratch.path(),
        probe_argv(&[
            "--stderr-text=first",
            "--detached-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &out,
        &err,
        StreamGroup::Owned,
    );
    spec.stdout = StreamOutput::Inherit;
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
    assert_eq!(err.bytes(), b"first");
    assert_eq!(out.bytes(), Vec::<u8>::new());
}

#[test]
fn streamed_stop_during_drain_cleans_up_the_owned_descendant() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-drain").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let (main_lock, main_marker) = lock_and_marker(scratch.path(), "main");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
            &format!("--alive-lock={}", main_lock.display()),
            &format!("--marker={}", main_marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let budget = CleanupBudget {
        drain: Duration::from_secs(3600),
        ..STREAM_BUDGET
    };
    let stop = stop_once_exited(&main_lock, &main_marker, 2);
    assert_eq!(
        run_streamed(spec, budget, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_terminal_stop_during_drain_returns_without_waiting() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let (main_lock, main_marker) = lock_and_marker(scratch.path(), "main");
    let gate = scratch.path().join("descendant.gate");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
            &format!("--descendant-gate={}", gate.display()),
            &format!("--alive-lock={}", main_lock.display()),
            &format!("--marker={}", main_marker.display()),
        ]),
        &sink,
        StreamGroup::Terminal,
    );
    let budget = CleanupBudget {
        drain: Duration::from_secs(3600),
        ..STREAM_BUDGET
    };
    let stop = stop_once_exited(&main_lock, &main_marker, 2);
    let outcome = run_streamed(spec, budget, &stop).expect("stop is an outcome");
    let descendant_running = dx_testing::alive_lock_held(&lock) && !marker.exists();
    fs::write(&gate, b"").expect("open the descendant gate");
    assert_released(&lock);
    assert_eq!(outcome, StreamOutcome::Cancelled { signal: 2i32 });
    assert!(
        descendant_running,
        "the run waited for the descendant holding stdout"
    );
}

#[cfg(unix)]
fn counting_probe(scratch: &Path) -> (Probe, PathBuf) {
    let log = scratch.join("owned.sigint");
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command
        .arg(format!("--count-sigint={}", log.display()))
        .arg("--sleep-ms=30000")
        .process_group(0);
    let child = Probe(command.spawn().expect("probe starts"));
    wait_armed(&log);
    (child, log)
}

#[cfg(unix)]
fn sigints(log: &Path, expected: usize) -> usize {
    let count = || fs::read(log).map_or(0, |bytes| bytes.len());
    dx_test_wait::watch_until(
        log,
        "the probe counting SIGINT",
        Duration::from_secs(5),
        || count() >= expected,
    )
    .unwrap();
    count()
}

#[cfg(unix)]
fn assert_survived(probe: &mut Probe) {
    assert_eq!(
        probe.0.try_wait().expect("probe status"),
        None,
        "the probe died from a forwarded SIGINT"
    );
}

#[cfg(unix)]
#[test]
fn owned_child_gets_every_forwarded_sigint() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-forward-owned").unwrap();
    let (mut child, log) = counting_probe(scratch.path());
    let target = -child.0.id().cast_signed();
    backend::send(target, 2);
    assert_eq!(sigints(&log, 1), 1);
    backend::send(target, 2);
    assert_eq!(sigints(&log, 2), 2);
    assert_survived(&mut child);
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_run_without_a_tty_puts_the_child_in_its_own_group() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        vec![
            OsString::from("/bin/cat"),
            OsString::from("/proc/self/stat"),
        ],
        &sink,
        StreamGroup::Terminal,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("cat runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    let stat = String::from_utf8(sink.bytes()).expect("utf-8 stat");
    let (_, after_name) = stat.rsplit_once(')').expect("stat names the command");
    let fields: Vec<&str> = after_name.split_whitespace().collect();
    let pid: i32 = stat
        .split_whitespace()
        .next()
        .expect("pid")
        .parse()
        .expect("pid");
    let group: i32 = fields.get(2).expect("pgrp").parse().expect("pgrp");
    assert_ne!(group, own_group(), "{stat}");
    if !terminal_foreground() {
        assert_eq!(group, pid, "{stat}");
        // LCOV_EXCL_START - reason: failure-only arm or message, never evaluated when the test passes, issue: 8104
    }
    // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
}

#[test]
fn streamed_withdraw_before_launch_never_spawns() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-withdraw-before").unwrap();
    let marker = scratch.path().join("child.finished");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[&format!("--marker={}", marker.display())]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &|| true).expect("withdraw is an outcome"),
        StreamOutcome::Withdrawn
    );
    settle_after_skipped_launch(scratch.path());
    assert!(!marker.exists(), "a withdrawn run launched its child");
}

#[test]
fn streamed_exit_before_withdraw_reports_the_exit() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&["--exit-code=3"]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &|| false).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(3))
    );
}

#[cfg(unix)]
#[test]
fn streamed_self_exit_stops_the_rest_of_the_owned_group() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-self-exit-group").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "leftover");
    let sink = Sink::default();
    let script = format!(
        "mkfifo '{up}' || exit 9; '{probe}' --alive-lock='{lock}' --marker='{marker}' --stdout-text=up --sleep-ms=30000 >'{up}' 2>/dev/null & head -c 2 '{up}' >/dev/null; exit 0",
        probe = dx_testing::process_probe().display(),
        lock = lock.display(),
        marker = marker.display(),
        up = scratch.path().join("up.fifo").display(),
    );
    let spec = streamed(
        scratch.path(),
        vec!["/bin/sh".into(), "-c".into(), script.into()],
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("shell runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
}

#[test]
fn streamed_self_exit_stops_a_descendant_holding_stdout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-self-exit-stdout").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_cut_short(&lock, &marker);
}

#[cfg(unix)]
#[test]
fn streamed_self_exit_leaves_a_detached_server_running() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-self-exit-server").unwrap();
    let lock = scratch.path().join("server.alive");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!(
                "--descendant-gate={}",
                scratch.path().join("descendant.gate").display()
            ),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_still_held(&lock);
    fs::write(scratch.path().join("descendant.gate"), b"").expect("open the descendant gate");
    assert_released(&lock);
}

#[test]
fn streamed_withdraw_terminates_the_owned_tree() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-withdraw").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "descendant");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&[
            "--spawn-descendant",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-marker={}", marker.display()),
        ]),
        &sink,
        StreamGroup::Owned,
    );
    let withdraw = withdraw_when_armed(&lock);
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &withdraw).expect("withdraw is an outcome"),
        StreamOutcome::Withdrawn
    );
    assert_cut_short(&lock, &marker);
}

#[cfg(unix)]
#[test]
fn streamed_withdraw_kills_a_tree_that_ignores_sigterm() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-stream-withdraw-ignored").unwrap();
    let (lock, marker) = lock_and_marker(scratch.path(), "child");
    let sink = Sink::default();
    let script = format!(
        "trap '' TERM; exec '{probe}' --alive-lock='{lock}' --marker='{marker}' --sleep-ms=30000",
        probe = dx_testing::process_probe().display(),
        lock = lock.display(),
        marker = marker.display(),
    );
    let spec = streamed(
        scratch.path(),
        vec!["/bin/sh".into(), "-c".into(), script.into()],
        &sink,
        StreamGroup::Owned,
    );
    let withdraw = withdraw_when_armed(&lock);
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &never, &withdraw).expect("withdraw is an outcome"),
        StreamOutcome::Withdrawn
    );
    assert_cut_short(&lock, &marker);
}

#[cfg(unix)]
#[test]
fn streamed_stop_during_withdraw_is_a_cancel() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let script = format!("trap '' TERM; {}", blocked(scratch.path()));
    let spec = streamed(
        scratch.path(),
        vec!["/bin/sh".into(), "-c".into(), script.into()],
        &sink,
        StreamGroup::Owned,
    );
    let consulted = AtomicBool::new(false);
    let fifo = scratch.path().join("blocked.fifo");
    let withdraw = || {
        let due = fifo.exists();
        if due {
            consulted.store(true, Ordering::SeqCst);
        }
        due
    };
    let stop = || consulted.load(Ordering::SeqCst).then_some(2i32);
    assert_eq!(
        run_streamed_until(spec, STREAM_BUDGET, &stop, &withdraw).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    assert!(
        consulted.load(Ordering::SeqCst),
        "withdraw was never consulted"
    );
}

#[cfg(unix)]
#[test]
fn streamed_null_stdin_reads_end_of_file() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let mut spec = streamed(
        scratch.path(),
        vec![
            "/bin/sh".into(),
            "-c".into(),
            "read line; echo \"read=$?\"".into(),
        ],
        &sink,
        StreamGroup::Owned,
    );
    spec.stdin = StreamStdin::Null;
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &never).expect("shell runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_eq!(sink.bytes(), b"read=1\n");
}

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
    let scratch = dx_test_scratch::scratch("dx-stream-held-run").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-stream-held-descendant").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-stream-held-sibling").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-stream-unheld").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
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
    let scratch = dx_test_scratch::scratch(prefix).unwrap();
    let mut parent = Command::new(env::current_exe().expect("test binary"))
        .arg("lifecycle::lifecycle_tests::streamed_held_parent_main")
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

#[test]
fn stream_group_follows_the_terminal_foreground() {
    assert_eq!(stream_group_for(true), StreamGroup::Terminal);
    assert_eq!(stream_group_for(false), StreamGroup::Owned);
    assert_eq!(stream_group(), stream_group_for(terminal_foreground()));
}

#[test]
fn a_stop_seen_after_spawning_cancels_the_run() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&["--sleep-ms=30000"]),
        &sink,
        StreamGroup::Owned,
    );
    let calls = AtomicUsize::new(0);
    let stop = || (calls.fetch_add(1, Ordering::SeqCst) > 0).then_some(2i32);
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
}

fn fake_alive(_target: i32) -> bool {
    let left = FAKE_ALIVE.load(Ordering::SeqCst);
    FAKE_ALIVE.store(left.saturating_sub(1), Ordering::SeqCst);
    left > 0
}

fn fake_send(target: i32, signo: i32) {
    FAKE_SENT.lock().unwrap().push((target, signo));
}

fn fake_kill(target: i32) {
    fake_send(target, 9);
}

fn fake_tree(alive_checks: usize) -> MutexGuard<'static, ()> {
    let guard = dx_testing::serial();
    FAKE_ALIVE.store(alive_checks, Ordering::SeqCst);
    FAKE_SENT.lock().unwrap().clear();
    guard
}

#[test]
fn a_leftover_tree_is_asked_to_withdraw_only_while_it_runs() {
    let _tree = fake_tree(1);
    assert!(withdraw_leftover(&FAKE_TREE, 7));
    assert!(!withdraw_leftover(&FAKE_TREE, 7));
    assert_eq!(*FAKE_SENT.lock().unwrap(), vec![(7i32, WITHDRAW_SIGNAL)]);
}

#[test]
fn a_tree_that_outlives_the_graceful_wait_is_killed() {
    let _tree = fake_tree(usize::MAX);
    let budget = CleanupBudget {
        graceful: Duration::from_millis(20),
        forced: Duration::ZERO,
        drain: Duration::ZERO,
    };
    settle_owned_tree(&FAKE_TREE, 7, budget);
    assert_eq!(*FAKE_SENT.lock().unwrap(), vec![(7i32, 9i32)]);
}

#[test]
fn a_tree_that_ends_in_the_graceful_wait_is_not_killed() {
    let _tree = fake_tree(0);
    settle_owned_tree(&FAKE_TREE, 7, STREAM_BUDGET);
    assert!(FAKE_SENT.lock().unwrap().is_empty());
}

#[cfg(windows)]
#[test]
fn windows_has_no_terminal_job_and_no_signals() {
    install_console_stop().expect("install the console handler");
    assert!(TerminalJob::start().is_none());
    backend::send_kill(1);
    assert!(!backend::tree_alive(1));
}

#[test]
fn a_prepared_command_keeps_its_removed_variable_out_of_the_child() {
    let _fork = dx_testing::forking();
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command
        .arg("--print-env=DX_PREPARED_PROBE")
        .env("DX_PREPARED_PROBE", "leaked")
        .env_remove("DX_PREPARED_PROBE");
    let outcome = run_command_until(
        &mut command,
        &CapturePolicy { max_bytes: 1024 },
        Duration::from_secs(20),
        Descendants::Owned,
        INTERACTIVE,
        &|| None,
    )
    .expect("runs");
    let (_, stdout, _) = finished(outcome, "unexpected outcome");
    assert_eq!(stdout, b"<unset>\n");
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

#[test]
fn console_ctrl_c_and_break_act_as_sigint() {
    assert_eq!(console_stop_signal(CtrlEvent::Interrupt), Some(2i32));
    assert_eq!(console_stop_signal(CtrlEvent::Break), Some(2i32));
    for other in [CtrlEvent::Close, CtrlEvent::Logoff, CtrlEvent::Shutdown] {
        assert_eq!(console_stop_signal(other), None);
    }
}

#[cfg(unix)]
#[test]
fn sending_a_signal_keeps_the_callers_errno() {
    const EINTR: i32 = 4;
    errno::set(EINTR);
    backend::send(i32::MAX - 1, 15);
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(EINTR));
}

#[test]
fn stream_stdin_is_null_only_for_an_inherited_terminal_in_an_own_group() {
    for requested in [StreamStdin::Inherit, StreamStdin::Null] {
        for own_group in [false, true] {
            for tty in [false, true] {
                let expected = if requested == StreamStdin::Inherit && own_group && tty {
                    StreamStdin::Null
                } else {
                    requested
                };
                assert_eq!(
                    stream_stdin(requested, own_group, tty),
                    expected,
                    "{requested:?} own_group={own_group} tty={tty}"
                );
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn a_stop_reaches_only_the_runs_still_registered() {
    static TABLE: [Slot; FORWARD_SLOTS] = [const { Slot::new() }; FORWARD_SLOTS];
    static SENT: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    fn ignore(_: i32) {}
    fn send(target: i32, signo: i32) {
        SENT.lock().unwrap().push(target);
        backend::send(target, signo);
    }
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-forward-table").unwrap();
    let (mut first_probe, first_log) = counting_probe(scratch.path());
    let other = dx_test_scratch::scratch("dx-forward-table-b").unwrap();
    let (second_probe, _) = counting_probe(other.path());
    let first = Forwarding::register_in(&TABLE, -first_probe.0.id().cast_signed());
    let mut second = Forwarding::register_in(&TABLE, -second_probe.0.id().cast_signed());
    second.clear();
    forward_from(&TABLE, 2, ignore, send);
    assert_eq!(*SENT.lock().unwrap(), [-first_probe.0.id().cast_signed()]);
    assert_eq!(sigints(&first_log, 1), 1);
    assert!(first.claimed());
    assert!(!second.claimed());
    assert_survived(&mut first_probe);
}

#[test]
fn a_stop_is_recorded_and_sent_to_each_registered_run() {
    static TABLE: [Slot; 2] = [const { Slot::new() }; 2];
    static RECORDED: AtomicI32 = AtomicI32::new(0);
    static SENT: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());
    fn record(signo: i32) {
        RECORDED.store(signo, Ordering::SeqCst);
    }
    fn send(target: i32, signo: i32) {
        SENT.lock().unwrap().push((target, signo));
    }
    let registered = Forwarding::register_in(&TABLE, 4242);
    forward_from(&TABLE, 2, record, send);
    assert_eq!(RECORDED.load(Ordering::SeqCst), 2i32);
    assert_eq!(*SENT.lock().unwrap(), vec![(4242i32, 2i32)]);
    assert!(registered.claimed());
}

#[test]
fn a_full_forwarding_table_registers_without_a_slot() {
    static TABLE: [Slot; 1] = [Slot::new()];
    let first = Forwarding::register_in(&TABLE, 4242);
    let second = Forwarding::register_in(&TABLE, 4243);
    assert!(second.slot.is_none());
    assert!(!second.claimed());
    drop(first);
    assert_eq!(TABLE[0].target.load(Ordering::SeqCst), 0i32);
}

#[cfg(unix)]
#[test]
fn a_stop_seen_after_registering_sends_one_sigint() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-forward-once").unwrap();
    let log = scratch.path().join("owned.sigint");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        vec![
            dx_testing::process_probe().into(),
            format!("--count-sigint={}", log.display()).into(),
            "--sleep-ms=30000".into(),
        ],
        &sink,
        StreamGroup::Owned,
    );
    let calls = AtomicUsize::new(0);
    let stop = || {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return None;
        }
        dx_test_wait::path_appears(&log, Duration::from_secs(10)).unwrap();
        Some(2i32)
    };
    assert_eq!(
        run_streamed(spec, STREAM_BUDGET, &stop).expect("stop is an outcome"),
        StreamOutcome::Cancelled { signal: 2i32 }
    );
    assert_eq!(sigints(&log, 1), 1);
}

#[test]
fn a_new_slot_is_free_and_unclaimed() {
    let slot = Slot::new();
    assert_eq!(slot.target.load(Ordering::SeqCst), 0i32);
    assert!(!slot.claimed.load(Ordering::SeqCst));
}

#[test]
fn a_zero_target_takes_no_slot() {
    static TABLE: [Slot; 1] = [Slot::new()];
    let forwarding = Forwarding::register_in(&TABLE, 0);
    assert!(forwarding.slot.is_none());
    assert!(!forwarding.claimed());
    assert_eq!(TABLE[0].target.load(Ordering::SeqCst), 0i32);
}

#[cfg(unix)]
#[test]
fn a_zero_target_is_never_signaled() {
    backend::send(0, 2);
    assert!(!backend::tree_alive(0));
}

#[test]
fn waiting_with_nothing_pending_returns() {
    let mut pending = Vec::new();
    await_drained(&mut pending, Instant::now() + Duration::from_millis(10));
    assert!(pending.is_empty());
}

#[test]
fn a_missing_pipe_drains_to_nothing() {
    let rx = drain_pipe(None::<io::Empty>, 16, Arc::default());
    assert!(matches!(
        collect(&rx, Instant::now() + Duration::from_secs(10)),
        Drain::Ready(buf) if buf.is_empty()
    ));
}

#[test]
fn a_drain_retries_interrupts_and_keeps_what_it_read_after_an_error() {
    let rx = drain_pipe(Some(FlakyPipe { reads: 0 }), 16, Arc::default());
    assert!(matches!(
        collect(&rx, Instant::now() + Duration::from_secs(10)),
        Drain::Ready(buf) if buf == b"ok"
    ));
}

#[cfg(unix)]
#[test]
fn a_child_that_ignores_term_is_killed_after_the_graceful_wait() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-lifecycle-").unwrap();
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

#[test]
fn env_names_fold_case_only_on_windows() {
    for (os, expected) in [
        (Os::Linux, "Path"),
        (Os::Macos, "Path"),
        (Os::Windows, "PATH"),
    ] {
        assert_eq!(
            env_key(&OsString::from("Path"), os),
            OsString::from(expected),
            "{os:?}"
        );
    }
}
