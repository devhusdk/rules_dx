#[cfg(windows)]
use crate::processes::servers_in_workspaces;
#[cfg(unix)]
use crate::processes::{Processes, owned_by, servers_in_workspaces_from};
use crate::processes::{alive, names_dir, normalized, rechecks_command_line};
use crate::testkit::held;
#[cfg(unix)]
use crate::testkit::{exited_unreaped, probe_command, stand_in, stop};
use dx_path::host::Os;
#[cfg(unix)]
use dx_process_core::procs;
#[cfg(unix)]
use std::path::Path;
use std::process;
#[cfg(windows)]
use std::process::Command;

#[test]
fn only_windows_rechecks_command_lines_before_killing() {
    assert!(!rechecks_command_line(Os::Linux));
    assert!(!rechecks_command_line(Os::Macos));
    assert!(rechecks_command_line(Os::Windows));
}

#[test]
fn matching_folds_case_only_on_windows() {
    assert_eq!(normalized(Os::Linux, r"C:\A\b"), "C:/A/b");
    assert_eq!(normalized(Os::Macos, r"C:\A\b"), "C:/A/b");
    assert_eq!(normalized(Os::Windows, r"C:\A\b"), "c:/a/b");
    let flag = "--workspace_directory=";
    let line = "java --workspace_directory=C:/Users/ME/w";
    assert!(names_dir(Os::Windows, line, flag, "c:/users/me/w"));
    assert!(!names_dir(Os::Linux, line, flag, "c:/users/me/w"));
    assert!(!names_dir(Os::Macos, line, flag, "c:/users/me/w"));
}

#[test]
fn workspace_match_accepts_backslashes_case_verbatim_prefix_and_quotes() {
    let flag = "--workspace_directory=";
    let line = "java.exe \"--workspace_directory=C:\\Users\\me\\.dxnb\\0\\w\\consumer\" --x";
    assert!(names_dir(Os::host(), line, flag, "C:/Users/me/.dxnb/0/w"));
    assert!(names_dir(
        Os::host(),
        line,
        flag,
        r"\\?\C:\Users\me\.dxnb\0\w"
    ));
    assert!(names_dir(
        Os::host(),
        line,
        flag,
        "C:/Users/me/.dxnb/0/w/consumer"
    ));
    assert_eq!(
        names_dir(Os::host(), line, flag, "c:/users/ME/.dxnb/0/w"),
        matches!(Os::host(), Os::Windows)
    );
    assert!(names_dir(
        Os::host(),
        "java\0--output_user_root=/b/0/u\0x",
        "",
        "/b/0/u"
    ));
    assert!(names_dir(
        Os::host(),
        "--workspace_directory=/a/ws",
        flag,
        "/a/ws/"
    ));
    let share = r"java.exe --workspace_directory=\\?\UNC\srv\s\w --x";
    assert!(names_dir(Os::host(), share, flag, r"\\srv\s\w"));
    assert!(names_dir(Os::host(), share, flag, r"\\?\UNC\srv\s\w"));
    assert!(!names_dir(Os::host(), share, flag, r"UNC\srv\s\w"));
}

#[test]
fn workspace_match_rejects_a_sibling_prefix() {
    let flag = "--workspace_directory=";
    assert!(!names_dir(
        Os::host(),
        "java --workspace_directory=/a/ws2",
        flag,
        "/a/ws"
    ));
    assert!(!names_dir(
        Os::host(),
        "java --workspace_directory=/a/ws2/x",
        flag,
        "/a/ws"
    ));
    assert!(!names_dir(
        Os::host(),
        "java --x--workspace_directory=/a/ws",
        flag,
        "/a/ws"
    ));
    assert!(!names_dir(
        Os::host(),
        "java --output_user_root=/b/0/u2",
        "",
        "/b/0/u"
    ));
    assert!(!names_dir(
        Os::host(),
        "java --workspace_directory=/a/ws",
        flag,
        ""
    ));
    assert!(names_dir(
        Os::host(),
        "java --workspace_directory=/a/ws2 --workspace_directory=/a/ws/c",
        flag,
        "/a/ws"
    ));
}

#[cfg(unix)]
#[test]
fn a_process_is_owned_only_when_its_command_line_names_the_user_root() {
    let root = Path::new("/nested/owned/root");
    let mut child = held(&[&root.to_string_lossy()]);
    let pid = child.id();
    let owned = owned_by(pid, root);
    let other = owned_by(pid, Path::new("/nested/other/root"));
    let unrelated = owned_by(process::id(), root);
    child.kill().expect("kill");
    let _status = child.wait().expect("wait");
    assert!(owned);
    assert!(!other);
    assert!(!unrelated);
    assert!(!owned_by(pid, root));
}

#[cfg(windows)]
#[test]
fn alive_sees_this_process_and_not_a_dead_child() {
    assert!(alive(process::id()));
    let mut child = Command::new("cmd")
        .args(["/C", "exit 259"])
        .spawn()
        .expect("spawn");
    let pid = child.id();
    let _unused = child.wait().expect("wait");
    assert!(!alive(pid));
}

#[cfg(unix)]
#[test]
fn alive_treats_an_unreaped_child_as_dead() {
    let mut child = probe_command(&["exit", "0"]).spawn().expect("spawn");
    let pid = child.id();
    exited_unreaped(pid);
    assert!(!alive(pid), "exited but unreaped child counted as alive");
    let _status = child.wait().expect("reap");
}

#[cfg(unix)]
#[test]
fn snapshot_finds_servers_by_workspace() {
    let dir = dx_test_scratch::tempdir("nested-table-");
    let workspaces = dir.path().join("w");
    let child = stand_in(&workspaces.join("consumer"));
    let pid = child.id();
    assert_eq!(
        servers_in_workspaces_from(&Processes::snapshot(), &workspaces),
        vec![pid]
    );
    stop(child, &workspaces);
}

#[cfg(unix)]
#[test]
fn snapshot_treats_zombies_as_gone() {
    let mut child = probe_command(&["exit", "0"]).spawn().expect("spawn true");
    let pid = child.id();
    exited_unreaped(pid);
    assert!(procs::zombie(pid));
    assert!(!alive(pid));
    drop(child.wait());
}

#[cfg(windows)]
#[test]
fn a_windows_server_under_the_workspaces_is_found_from_the_native_process_table() {
    let scratch = dx_test_scratch::tempdir("dx-tools-testing-nested-");
    let workspace = scratch.path().join("ws");
    let flag = format!("--workspace_directory={}", workspace.display());
    let mut child = held(&[&flag]);
    let pid = child.id();
    let found = servers_in_workspaces(scratch.path()).contains(&pid);
    let elsewhere = servers_in_workspaces(&scratch.path().join("other")).contains(&pid);
    child.kill().expect("kill");
    let _unused = child.wait().expect("wait");
    assert!(found);
    assert!(!elsewhere);
}
