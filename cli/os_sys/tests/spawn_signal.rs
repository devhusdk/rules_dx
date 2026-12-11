use dx_os_sys::process::SIGHUP;
use dx_os_sys::spawn::ignore_signal;
use dx_testing::CommandExt as _;
use std::process::Command;

#[test]
fn a_child_can_start_with_a_signal_ignored() {
    let mut command = Command::new("/bin/sh");
    let _unused = command.args(["-c", "kill -HUP $$; echo alive"]);
    ignore_signal(&mut command, SIGHUP);
    let output = command.run_output().expect("sh");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"alive\n");
}
