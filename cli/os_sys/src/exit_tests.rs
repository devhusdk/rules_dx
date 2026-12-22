use crate::exit::{Running, wait_gone};
use core::time::Duration;
use std::env;
use std::io;
use std::io::Read as _;
use std::process::{Child, Command, Stdio};

const CHILD: &str = "DX_OS_SYS_EXIT_CHILD";

#[test]
fn holds_until_stdin_closes() {
    if env::var_os(CHILD).is_some() {
        drop(io::stdin().read_to_end(&mut Vec::new()));
    }
}

fn holder() -> Child {
    Command::new(env::current_exe().expect("exe"))
        .args(["--exact", "exit_tests::holds_until_stdin_closes"])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("spawn")
}

#[test]
fn a_process_opened_before_it_exits_is_known_to_be_gone_after_it_is_reaped() {
    let mut child = holder();
    let running = Running::open(child.id())
        .expect("open")
        .expect("the child runs");
    let running = running
        .wait(Duration::ZERO)
        .expect("wait while running")
        .expect("the child still runs");
    assert!(child.wait().expect("reap").success());
    assert!(running.wait(Duration::ZERO).expect("wait").is_none());
}

#[test]
fn returns_once_the_process_exits() {
    let mut child = holder();
    let pid = child.id();
    assert!(!wait_gone(pid, Duration::ZERO).expect("wait while running"));
    drop(child.stdin.take());
    assert!(wait_gone(pid, dx_test_wait::time_left()).expect("wait for exit"));
    assert!(child.wait().expect("reap").success());
}

#[test]
fn a_missing_pid_is_already_gone() {
    assert!(wait_gone(0x7fff_fff0, Duration::ZERO).expect("wait"));
}
