use super::*;
use crate::process::{SIGKILL, group_of, signal};
use crate::tty::{foreground_group, open_pty};
use std::process::Stdio;

#[test]
fn a_child_in_a_terminal_leads_its_foreground_group() {
    let (master, slave) = open_pty().expect("pty");
    let mut command = Command::new("/bin/cat");
    let _unused1 = command.stdin(Stdio::piped());
    in_terminal(&mut command, slave);
    let mut child = command.spawn().expect("cat");
    let pid = i32::try_from(child.id()).expect("pid");
    let held = foreground_group(&master);
    let group = group_of(pid);
    signal(pid, SIGKILL).expect("kill");
    let _unused2 = child.wait().expect("wait");
    assert_eq!(held.expect("tcgetpgrp"), pid);
    assert_eq!(group.expect("getpgid"), pid);
}
