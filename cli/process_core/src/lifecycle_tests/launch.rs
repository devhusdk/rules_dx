use super::support::{INTERACTIVE, ambient_probe_env, controlled_spec, finished, probe_argv};
use crate::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, EnvPolicy, Exit, STOP_SIGNALS,
    SpawnSpec, backend, exit_from, group_stop, poll_exit, run, run_command_until, run_within,
};
use core::time::Duration;
use std::ffi::OsString;
use std::io;
use std::process::Command;
use std::time::Instant;

#[test]
fn controlled_launch_delivers_only_the_declared_environment() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
fn a_failed_exit_never_becomes_a_zero_byte() {
    for (exit, byte) in [
        (Exit::Code(0), 0),
        (Exit::Code(255), 255),
        (Exit::Code(256), 1),
        (Exit::Code(-0x4000_0000), 1),
        (Exit::Signal(9), 1),
    ] {
        assert_eq!(exit.byte(), byte, "{exit:?}");
    }
}

#[test]
fn signal_exit_is_distinct_from_an_exit_code() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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

#[test]
fn a_tight_budget_drains_large_output_concurrently() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let mut spec = controlled_spec(scratch.path(), Vec::new(), Duration::from_secs(10));
    spec.capture = CapturePolicy { max_bytes: 16 };
    let err = run(&spec).expect_err("empty argv");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_missing_binary_is_an_io_error() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let spec = controlled_spec(
        scratch.path(),
        vec![OsString::from("/nonexistent-dx-tool-9f2c1d")],
        Duration::from_secs(10),
    );
    let _unused: io::Error = run(&spec).expect_err("a missing binary fails");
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
