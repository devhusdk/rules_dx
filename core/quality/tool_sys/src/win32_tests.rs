#![cfg(windows)]

use crate::win32::{
    Access, CREATE_SUSPENDED, creation_time, disinherit_std_handles, exit_code, is_running, open,
    other_file_users, processes, resume, resume_child, resume_thread, suspend, system_dirs,
    terminate, total_physical_memory, wait, working_set_bytes,
};
use core::time::Duration;
use std::env;
use std::fs::{self, File};
use std::os::windows::io::AsHandle as _;
use std::os::windows::process::CommandExt as _;
use std::process::{self, Command, Stdio};
use std::time::Instant;

pub(crate) fn child(code: Option<i32>) -> Command {
    let [system, _] = system_dirs().expect("system dirs");
    let mut command = Command::new(system.join("cmd.exe"));
    let _unused1 = match code {
        Some(value) => command
            .args(["/d", "/c", "exit", &value.to_string()])
            .stdin(Stdio::null()),
        None => command.args(["/d", "/q", "/k"]).stdin(Stdio::piped()),
    };
    command
}

#[test]
fn this_process_is_running_and_has_a_start_and_a_working_set() {
    let me = open(process::id(), Access::Wait).expect("open self");
    assert!(is_running(me.as_handle()).expect("wait"));
    assert!(
        creation_time(me.as_handle()).expect("times") > 0,
        "creation time"
    );
    assert!(
        working_set_bytes(me.as_handle()).expect("memory") > 0,
        "working set"
    );
}

#[test]
fn an_exited_child_is_not_running() {
    let mut child = child(Some(0i32)).spawn().expect("spawn");
    let _status = child.wait().expect("wait");
    assert!(!is_running(child.as_handle()).expect("wait"));
}

#[test]
fn a_query_only_handle_cannot_be_waited_on() {
    let me = open(process::id(), Access::Query).expect("open self");
    drop(is_running(me.as_handle()).expect_err("query-only handle"));
}

#[test]
fn a_file_handle_has_no_process_times_or_memory() {
    let file = File::open(env::current_exe().expect("exe")).expect("open");
    drop(creation_time(file.as_handle()).expect_err("file handle"));
    drop(working_set_bytes(file.as_handle()).expect_err("file handle"));
}

#[test]
fn a_terminate_handle_opens_this_process() {
    drop(open(process::id(), Access::Terminate).expect("open self"));
}

#[test]
fn an_unknown_pid_does_not_open() {
    drop(open(u32::MAX - 2, Access::Query).expect_err("unknown pid"));
}

#[test]
fn the_process_table_lists_this_process_and_its_parent() {
    let me = process::id();
    let table = processes().expect("snapshot");
    let entry = table.iter().find(|entry| entry.pid == me).expect("self");
    assert_ne!(entry.exe, "", "executable name");
}

#[test]
fn a_suspended_child_resumes() {
    let mut child = child(Some(3i32))
        .creation_flags(CREATE_SUSPENDED)
        .spawn()
        .expect("spawn");
    resume_child(&child).expect("resume");
    assert_eq!(child.wait().expect("wait").code(), Some(3i32));
}

#[test]
fn the_machine_has_physical_memory() {
    assert!(
        total_physical_memory().expect("memory") > 0,
        "physical memory"
    );
}

#[test]
fn a_suspended_child_resumes_and_terminates_with_the_given_code() {
    let mut child = child(None).spawn().expect("spawn");
    suspend(child.id()).expect("suspend");
    resume(child.id()).expect("resume");
    terminate(child.id(), 7).expect("terminate");
    assert_eq!(child.wait().expect("wait").code(), Some(7i32));
}

#[test]
fn an_exited_child_cannot_be_suspended_resumed_or_terminated() {
    let mut child = child(Some(0i32)).spawn().expect("spawn");
    let pid = child.id();
    let _status = child.wait().expect("wait");
    drop(child);
    drop(suspend(pid).expect_err("suspend"));
    drop(resume(pid).expect_err("resume"));
    drop(terminate(pid, 1).expect_err("terminate"));
}

#[test]
fn std_handles_can_be_made_uninheritable() {
    disinherit_std_handles().expect("disinherit");
}

#[test]
fn a_waited_child_reports_its_exit_code() {
    let child = child(Some(7i32)).spawn().expect("spawn");
    assert!(wait(child.as_handle(), None).expect("wait"));
    assert_eq!(exit_code(child.as_handle()).expect("exit code"), 7);
}

#[test]
fn a_running_process_times_out_and_is_still_active() {
    let me = open(process::id(), Access::Wait).expect("open self");
    assert!(!wait(me.as_handle(), Some(Duration::from_millis(1))).expect("wait"));
    assert_eq!(exit_code(me.as_handle()).expect("exit code"), 259);
}

#[test]
fn a_wait_that_times_out_used_up_its_whole_limit() {
    let me = open(process::id(), Access::Wait).expect("open self");
    let limit = Duration::from_micros(1_900);
    for _ in 0..20 {
        let start = Instant::now();
        assert!(!wait(me.as_handle(), Some(limit)).expect("wait"));
        let waited = start.elapsed();
        assert!(waited >= limit, "{waited:?} of {limit:?}");
    }
}

#[test]
fn a_duplicate_handle_opens_this_process() {
    drop(open(process::id(), Access::Duplicate).expect("open self"));
}

#[test]
fn a_file_handle_is_not_a_process_or_thread() {
    let file = File::open(env::current_exe().expect("exe")).expect("open");
    drop(exit_code(file.as_handle()).expect_err("file handle"));
    drop(resume_thread(file.as_handle()).expect_err("file handle"));
}

#[test]
fn a_query_only_handle_cannot_be_waited_on_forever() {
    let me = open(process::id(), Access::Query).expect("open self");
    drop(wait(me.as_handle(), None).expect_err("query-only handle"));
}

#[test]
fn the_system_directory_is_inside_the_windows_directory() {
    let [system, windows] = system_dirs().expect("system dirs");
    assert!(system.is_dir(), "{}", system.display());
    assert_eq!(system.parent(), Some(windows.as_path()));
}

#[test]
fn a_running_program_is_a_user_of_its_own_file() {
    let scratch = dx_test_scratch::tempdir("dx-file-users-");
    let [system, _] = system_dirs().expect("system dirs");
    let program = scratch.path().join("copied.exe");
    let _bytes = fs::copy(system.join("cmd.exe"), &program).expect("copy");
    let before = other_file_users(&program).expect("unused");
    let mut child = Command::new(&program)
        .args(["/d", "/q", "/k"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn");
    let after = other_file_users(&program).expect("used");
    child.kill().expect("kill");
    let _status = child.wait().expect("wait");
    assert!(!before.contains(&child.id()), "{before:?}");
    assert!(after.contains(&child.id()), "{after:?}");
    drop(other_file_users(&scratch.path().join("absent")).expect_err("missing file"));
    scratch.close().expect("cleanup");
}
