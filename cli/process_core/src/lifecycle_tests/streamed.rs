use super::support::{
    STREAM_BUDGET, Sink, ambient_probe_env, never, probe_argv, streamed, streamed_both,
    until_end_of_output,
};
use crate::lifecycle::{
    EnvPolicy, Exit, StreamGroup, StreamOutcome, StreamStdin, run_command_streamed, run_streamed,
    stream_group, stream_group_for, stream_stdin, terminal_foreground,
};
#[cfg(target_os = "linux")]
use dx_os_sys::process::own_group;
#[cfg(target_os = "linux")]
use std::ffi::OsString;
use std::io;
use std::process::Command;

#[test]
fn streamed_exit_code_and_stdout_reach_the_caller() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    for group in [StreamGroup::Owned, StreamGroup::Terminal] {
        let sink = Sink::default();
        let spec = streamed(
            scratch.path(),
            probe_argv(&["--stdout-text=hello", "--exit-code=3"]),
            &sink,
            group,
        );
        assert_eq!(
            run_streamed(spec, until_end_of_output(), &never).expect("probe runs"),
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let sink = Sink::default();
    let spec = streamed(
        scratch.path(),
        probe_argv(&["--stdout-bytes=4194304"]),
        &sink,
        StreamGroup::Owned,
    );
    assert_eq!(
        run_streamed(spec, until_end_of_output(), &never).expect("probe runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_eq!(sink.bytes().len(), 0x40_0000);
}

#[test]
fn streamed_controlled_env_delivers_only_the_declared_entries() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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

#[test]
fn streamed_empty_argv_is_rejected() {
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
    let sink = Sink::default();
    let spec = streamed(scratch.path(), Vec::new(), &sink, StreamGroup::Owned);
    let err = run_streamed(spec, STREAM_BUDGET, &never).expect_err("empty argv");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn streamed_stderr_reaches_its_own_sink() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
            run_streamed(spec, until_end_of_output(), &never).expect("probe runs"),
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

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_run_without_a_tty_puts_the_child_in_its_own_group() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
        run_streamed(spec, until_end_of_output(), &never).expect("cat runs"),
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

#[cfg(unix)]
#[test]
fn streamed_null_stdin_reads_end_of_file() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-lifecycle-");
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
        run_streamed(spec, until_end_of_output(), &never).expect("shell runs"),
        StreamOutcome::Exited(Exit::Code(0))
    );
    assert_eq!(sink.bytes(), b"read=1\n");
}

#[test]
fn stream_group_follows_the_terminal_foreground() {
    assert_eq!(stream_group_for(true), StreamGroup::Terminal);
    assert_eq!(stream_group_for(false), StreamGroup::Owned);
    assert_eq!(stream_group(), stream_group_for(terminal_foreground()));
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
