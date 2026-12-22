use super::scan::unseen_servers;
use super::system::slot_rc_in;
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
fn slot_settings_are_the_same_before_and_after_dx_wrote_them() {
    let scratch = dx_test_scratch::tempdir("dx-slot-rc-");
    let file = scratch.path().join("user.bazelrc");
    dx_testing::write(
        &scratch.path().join(".bazelrc"),
        "try-import %workspace%/user.bazelrc\n",
    );
    let settings = || slot_rc_in(&|_| None, scratch.path());
    dx_testing::write(&file, "common --config=mine\n");
    let first = settings();
    let block = |lines: &[String]| {
        format!(
            "# dx: worktree slot settings begin\n{}\n# dx: worktree slot settings end\n",
            lines.join("\n")
        )
    };
    dx_testing::write(&file, format!("{}common --config=mine\n", block(&first)));
    assert_eq!(settings(), first);
    dx_testing::write(
        &file,
        format!("{}startup --max_idle_secs=7\n", block(&first)),
    );
    let own = settings();
    let idle = |lines: &[String]| lines.iter().any(|line| line.contains("--max_idle_secs"));
    assert!(idle(&first) && !idle(&own), "{first:?} {own:?}");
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
