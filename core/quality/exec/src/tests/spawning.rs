use super::{fake_tool, temp};
use crate::spawn::{Output, run, run_until, unended, within};
use core::iter;
use core::time::Duration;
use dx_host::Os;
#[cfg(windows)]
use dx_tool_sys::win32::{other_file_users, processes};
use std::env;
use std::ffi::OsString;
#[cfg(windows)]
use std::fs;
use std::io::{Error, ErrorKind};
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;

fn system_root() -> Option<(OsString, OsString)> {
    (Os::host() == Os::Windows)
        .then(|| env::var_os("SystemRoot"))
        .flatten()
        .map(|value| (OsString::from("SystemRoot"), value))
}

fn probe(given: &[OsString], cwd: &Path, vars: &[(&str, &str)]) -> Output {
    let argv: Vec<OsString> = iter::once(dx_testing::process_probe().into_os_string())
        .chain(given.iter().cloned())
        .collect();
    let env: Vec<(OsString, OsString)> = vars
        .iter()
        .map(|&(key, value)| (OsString::from(key), OsString::from(value)))
        .chain(system_root())
        .collect();
    run(&argv, cwd, &env, dx_test_wait::time_left()).expect("probe runs")
}

#[test]
fn a_tool_sees_only_the_environment_it_is_given() {
    let root = temp("spawn_env");
    let out = probe(
        &[OsString::from("--print-env-all")],
        &root,
        &[("DX_GIVEN", "a=b c")],
    );
    assert_eq!(out.exit, Ok(0));
    let text = String::from_utf8(out.stdout).expect("listing is text");
    let given = |line: &str| line == "DX_GIVEN=a=b c";
    assert!(text.lines().any(given), "{text}");
    let added_by_the_host: &[&str] = match Os::host() {
        Os::Macos => &["__CF_USER_TEXT_ENCODING"],
        Os::Windows => &["PROCESSOR_ARCHITECTURE", "SystemRoot"],
        _ => &[],
    };
    let coverage = "__LLVM_PROFILE_RT_INIT_ONCE";
    for line in text.lines().filter(|line| !given(line)) {
        let (key, _) = line.split_once('=').expect("KEY=VALUE line");
        assert!(
            key == coverage || added_by_the_host.contains(&key),
            "{key} leaked"
        );
    }
}

#[test]
fn a_tool_gets_its_arguments_unchanged() {
    let root = temp("spawn_args");
    let args: Vec<OsString> = [
        "--print-argv",
        "--stderr-text=with space",
        "--stderr-text=quote\"back\\slash'tick`dollar$",
        "--stderr-text=uni\u{e7}\u{f8}d\u{e9}-\u{5b57}-\u{1f980}",
        "--stderr-text=",
        "--stderr-text=--mode",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let out = probe(&args, &root, &[]);
    assert_eq!(out.exit, Ok(0));
    let text = String::from_utf8(out.stdout).expect("probe prints text");
    let seen: Vec<OsString> = text.lines().map(OsString::from).collect();
    assert_eq!(seen, args);
}

#[test]
fn both_streams_and_the_exit_code_are_captured_byte_for_byte() {
    let root = temp("spawn_streams");
    let out = probe(
        &[
            "--stdout-text=out:",
            "--stdout-bytes=2",
            "--stderr-text=err:",
            "--stderr-bytes=1",
            "--exit-code=5",
        ]
        .map(OsString::from),
        &root,
        &[],
    );
    assert_eq!(out.exit, Ok(5));
    assert_eq!(out.stdout, b"out:\0\0");
    assert_eq!(out.stderr, b"err:\0");
}

#[test]
fn output_far_larger_than_a_pipe_is_captured_whole() {
    let root = temp("spawn_large");
    let size = 8 * 1024 * 1024 + 1;
    let out = probe(
        &[OsString::from(format!("--stdout-bytes={size}"))],
        &root,
        &[],
    );
    assert_eq!(out.exit, Ok(0));
    assert_eq!(out.stdout.len(), size);
    assert!(out.stderr.is_empty(), "{:?}", out.stderr);
}

#[test]
fn a_descendant_that_outlives_a_clean_exit_is_ended() {
    let root = temp("spawn_descendant");
    let marker = root.join("descendant.finished");
    let lock = root.join("descendant.alive");
    let out = probe(
        &[
            OsString::from("--exit-code=0"),
            OsString::from("--spawn-descendant"),
            OsString::from("--detached-descendant"),
            OsString::from("--descendant-hold"),
            OsString::from(format!("--descendant-marker={}", marker.display())),
            OsString::from(format!("--descendant-alive-lock={}", lock.display())),
        ],
        &root,
        &[],
    );
    assert_eq!(out.exit, Ok(0));
    dx_testing::assert_alive_lock_released(&lock);
    assert!(!marker.exists(), "the descendant ran to the end");
}

// Why: a virus scanner or another service may have the new files open, and that says nothing about the run. A process of the run that is still ending may have no name left.
#[cfg(windows)]
fn users_from_the_run(path: &Path) -> Vec<u32> {
    let users = other_file_users(path).expect("users");
    let running = processes().expect("processes");
    users
        .into_iter()
        .filter(|pid| {
            running
                .iter()
                .find(|entry| entry.pid == *pid)
                .is_none_or(|entry| entry.exe == "probe.exe")
        })
        .collect()
}

#[cfg(windows)]
#[test]
fn a_descendant_holds_nothing_once_the_run_returns() {
    let root = temp("spawn_released");
    let dir = root.join("tree");
    fs::create_dir_all(&dir).expect("dir");
    let program = dir.join("probe.exe");
    let probe = fs::read(dx_testing::process_probe()).expect("probe");
    fs::write(&program, probe).expect("copy the probe");
    let lock = dir.join("descendant.alive");
    let argv = [
        program.clone().into_os_string(),
        OsString::from("--exit-code=0"),
        OsString::from("--spawn-descendant"),
        OsString::from("--detached-descendant"),
        OsString::from("--descendant-quiet"),
        OsString::from("--descendant-hold"),
        OsString::from(format!("--descendant-alive-lock={}", lock.display())),
    ];
    let env: Vec<(OsString, OsString)> = system_root().into_iter().collect();
    let out = run(&argv, &dir, &env, dx_test_wait::time_left()).expect("probe runs");
    assert_eq!(out.exit, Ok(0));
    let held: Vec<(&PathBuf, Vec<u32>)> = [&dir, &program, &lock]
        .into_iter()
        .map(|path| (path, users_from_the_run(path)))
        .filter(|(_, users)| !users.is_empty())
        .collect();
    assert!(held.is_empty(), "{held:?}");
}

#[test]
fn processes_that_do_not_end_never_hide_what_the_tool_did() {
    let left = Error::new(ErrorKind::TimedOut, "process 7 is still ending");
    let late = Error::new(ErrorKind::UnexpectedEof, "tool timed out after 1s");
    for (tool, kind, want) in [
        (
            Ok(()),
            ErrorKind::TimedOut,
            "the tool's processes did not end: process 7 is still ending",
        ),
        (
            Err(late),
            ErrorKind::UnexpectedEof,
            "tool timed out after 1s; the tool's processes did not end: process 7 is still ending",
        ),
    ] {
        let err = unended(tool, &left);
        assert_eq!(err.kind(), kind);
        assert_eq!(err.to_string(), want);
    }
}

#[test]
fn a_tool_that_times_out_keeps_what_it_printed() {
    let root = temp("timeout_output");
    let printed = root.join("printed");
    let argv = [
        OsString::from(fake_tool()),
        OsString::from("report_and_sleep"),
        printed.clone().into_os_string(),
    ];
    let env: Vec<(OsString, OsString)> = system_root().into_iter().collect();
    let err = run_until(&argv, &root, &env, |finished| {
        dx_test_wait::path_appears(&printed, dx_test_wait::time_left()).expect("the tool prints");
        within(finished, Duration::ZERO)
    })
    .expect_err("timeout");
    assert_eq!(
        err.to_string(),
        "tool timed out after 0s; last output:\nchecking the first file"
    );
}
