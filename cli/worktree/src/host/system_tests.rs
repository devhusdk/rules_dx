use super::{Host as _, SYSTEM};
use std::process;
use std::process::Command;

#[test]
fn this_process_is_alive_and_a_reaped_child_is_not() {
    let host = SYSTEM;
    assert!(host.process_alive(process::id()));
    let mut child = Command::new(dx_testing::process_probe())
        .spawn()
        .expect("spawn");
    let pid = child.id();
    let _unused5 = child.wait().expect("wait");
    assert!(!host.process_alive(pid));
}
