use super::{Host as _, SYSTEM};
use dx_path::host::Os;
use std::process;
use std::process::Command;

#[test]
fn this_process_is_alive_and_a_reaped_child_is_not() {
    let host = SYSTEM;
    assert!(host.process_alive(process::id()));
    let mut child = if Os::host() == Os::Windows {
        Command::new("cmd").args(["/C", "exit 0"]).spawn()
    } else {
        Command::new("true").spawn()
    }
    .expect("spawn");
    let pid = child.id();
    let _unused5 = child.wait().expect("wait");
    assert!(!host.process_alive(pid));
}
