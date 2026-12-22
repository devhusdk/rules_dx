#[cfg(target_os = "macos")]
use super::Foreign;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::LINEAGE_LIMIT;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::Seen;
use super::{Processes, UnseenServers};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use core::iter;
#[cfg(target_os = "macos")]
use dx_os_sys::macos::{Unread, all_pids, open_paths, parent_and_name};
use dx_path::host::Os;
#[cfg(target_os = "macos")]
use std::process;

#[cfg(target_os = "linux")]
pub(super) mod linux;
#[cfg(target_os = "linux")]
pub(super) use self::linux::{scan, sees_host_processes};

#[cfg(any(target_os = "linux", target_os = "macos"))]
type Found = Vec<(u32, Seen)>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn lineage(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> impl Iterator<Item = u32> {
    iter::successors(Some(pid), move |current| {
        parent(*current).filter(|next| *next != 0 && next != current)
    })
    .take(LINEAGE_LIMIT)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn by_lineage(found: impl Iterator<Item = (u32, Seen)>, ancestors: &[u32]) -> Processes {
    let (lineage_seen, others): (Found, Found) =
        found.partition(|&(pid, _)| ancestors.contains(&pid));
    let seen_only = |pairs: Found| pairs.into_iter().map(|(_, seen)| seen).collect();
    Processes::known(seen_only(others)).with_ancestors(seen_only(lineage_seen))
}

#[cfg(target_os = "macos")]
pub(super) fn scan() -> Processes {
    let Some(pids) = all_pids() else {
        return Processes::unknown();
    };
    let caller = process::id();
    let parent = |pid: u32| parent_and_name(i32::try_from(pid).ok()?).map(|(ppid, _)| ppid);
    let ancestors: Vec<u32> = lineage(caller, parent).skip(1).collect();
    let found = pids.into_iter().filter_map(|pid| {
        let number = u32::try_from(pid).ok().filter(|number| *number != caller)?;
        if parent_and_name(pid).is_some_and(|(_, name)| name == "git") {
            return None;
        }
        match open_paths(pid) {
            Ok(paths) => Some((number, Seen::Paths(paths))),
            Err(Unread::Foreign { gid, uid }) => Some((
                number,
                Seen::Foreign(Foreign::new(uid, vec![gid], Vec::new())),
            )),
            Err(Unread::Gone) => None,
            Err(_) => Some((number, Seen::Unknown)),
        }
    });
    by_lineage(found, &ancestors)
}

#[cfg(not(target_os = "linux"))]
pub(super) const fn sees_host_processes() -> bool {
    true
}

// Why: on macOS and Windows containers run in a virtual machine, and neither their processes nor their file locks reach the host. On macOS only a server in a Linux container writes its start time, but on Windows every server does.
pub(super) const fn unseen_servers(os: Os, sees_host_processes: bool) -> UnseenServers {
    match os {
        Os::Linux if sees_host_processes => UnseenServers::None,
        Os::Macos if sees_host_processes => UnseenServers::InLinuxContainers,
        _ => UnseenServers::Any,
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) const fn scan() -> Processes {
    Processes::unknown()
}
