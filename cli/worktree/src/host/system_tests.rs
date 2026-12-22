use super::scan::unseen_servers;
use super::{Host as _, SYSTEM, UnseenServers};
use dx_path::host::Os;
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

#[test]
fn only_on_a_linux_host_does_every_server_show_in_the_process_list() {
    for (os, on_host) in [
        (Os::Linux, UnseenServers::None),
        (Os::Macos, UnseenServers::InLinuxContainers),
        (Os::Windows, UnseenServers::Any),
    ] {
        assert_eq!(unseen_servers(os, true), on_host);
        assert_eq!(unseen_servers(os, false), UnseenServers::Any, "{os:?}");
    }
}
