use crate::layout::WORKSPACES;
use crate::processes::{kill_servers_in_workspaces, servers_in_workspaces};
use crate::shared;
use core::time::Duration;
use dx_os_sys::exit;
use std::fs;
use std::fs::File;
use std::path::Path;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;

pub(crate) const REAP_ENV: &str = "DX_NESTED_REAP";

const REAPER_LOG: &str = "reaper.log";

pub(crate) const REAPER_WAITING: &str = "nested bazel reaper: waiting for owner";

#[cfg(unix)]
pub(crate) fn spawn_reaper(
    launcher: &Path,
    owner: u32,
    home: &Path,
    stderr: Stdio,
) -> Option<Child> {
    use std::os::unix::process::CommandExt as _;
    let workspaces = home.join(WORKSPACES);
    Command::new(launcher)
        .env(REAP_ENV, owner.to_string())
        .arg(&workspaces)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .process_group(0)
        .spawn()
        .ok()
}

#[cfg(windows)]
pub(crate) fn spawn_reaper(
    launcher: &Path,
    owner: u32,
    home: &Path,
    stderr: Stdio,
) -> Option<Child> {
    use std::os::windows::process::CommandExt as _;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let workspaces = home.join(WORKSPACES);
    Command::new(launcher)
        .env(REAP_ENV, owner.to_string())
        .arg(&workspaces)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .ok()
}

pub(crate) fn reaper_log(home: &Path) -> Stdio {
    File::create(home.join(REAPER_LOG)).map_or_else(|_| Stdio::null(), Into::into)
}

pub(crate) fn pid_list(pids: &[u32]) -> String {
    let names: Vec<String> = pids.iter().map(u32::to_string).collect();
    format!("[{}]", names.join(", "))
}

pub(crate) fn reap(owner: &str, workspaces: &Path) -> i32 {
    let Ok(owner_pid) = owner.parse::<u32>() else {
        shared::warn(&format!("nested bazel shim: {REAP_ENV} is not a pid"));
        return 2;
    };
    shared::warn(&format!("{REAPER_WAITING} {owner_pid}"));
    loop {
        match exit::wait_gone(owner_pid, Duration::from_secs(3600)) {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) => {
                shared::warn(&format!(
                    "nested bazel reaper: cannot wait for owner {owner_pid}: {error}"
                ));
                return 2;
            }
        }
    }
    let real = fs::canonicalize(workspaces).unwrap_or_else(|_| workspaces.to_path_buf());
    shared::warn(&format!(
        "nested bazel reaper: owner {owner_pid} is gone; sweeping {} and {}",
        workspaces.display(),
        real.display()
    ));
    for root in [workspaces, real.as_path()] {
        let seen = servers_in_workspaces(root);
        let left = kill_servers_in_workspaces(root);
        shared::warn(&format!(
            "nested bazel reaper: {}: saw {}, survivors {}",
            root.display(),
            pid_list(&seen),
            pid_list(&left)
        ));
    }
    0
}
