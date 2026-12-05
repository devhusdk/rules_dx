use crate::procs;
use dx_os_sys::process::{self, Presence};
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::io;
use std::os::unix::process::parent_id;

pub(super) fn group_alive(pgid: i32) -> bool {
    pgid > 1i32 && process::probe(pgid.saturating_neg()) == Presence::Reachable
}

pub(super) fn own_groups() -> Vec<i32> {
    let parent = i32::try_from(parent_id()).unwrap_or(0i32);
    vec![
        process::own_group(),
        process::own_session().unwrap_or(-1),
        process::group_of(parent).unwrap_or(-1),
    ]
}

pub(super) fn boot_id() -> String {
    procs::boot_id().unwrap_or_else(|| "-".to_owned())
}

pub(super) fn gone(pid: i32) -> bool {
    process::probe(pid) == Presence::Missing
}

#[cfg(target_os = "linux")]
pub(super) fn leader(pid: i32) -> super::Leader {
    settle_leader(
        leader_from_stat(fs::read_to_string(format!("/proc/{pid}/stat"))),
        || gone(pid),
    )
}

#[cfg(target_os = "linux")]
pub(super) fn settle_leader(read: super::Leader, gone: impl FnOnce() -> bool) -> super::Leader {
    match read {
        super::Leader::Unknown if gone() => super::Leader::Absent,
        other @ (super::Leader::Present(_) | super::Leader::Absent | super::Leader::Unknown) => {
            other
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn leader_from_stat(stat: io::Result<String>) -> super::Leader {
    use super::Leader;
    match stat {
        Ok(contents) => contents
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(19).map(str::to_owned))
            .map_or(Leader::Unknown, Leader::Present),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Leader::Absent,
        Err(_) => Leader::Unknown,
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn leader(pid: i32) -> super::Leader {
    use super::Leader;
    if gone(pid) {
        return Leader::Absent;
    }
    start_time(pid).map_or(Leader::Unknown, Leader::Present)
}

pub(super) fn signal_group(pgid: i32, signo: i32) {
    if pgid > 1i32 {
        drop(process::signal(pgid.saturating_neg(), signo));
    }
}

#[cfg(target_os = "linux")]
pub(super) fn namespace() -> String {
    fs::read_link("/proc/self/ns/pid")
        .map_or_else(|_| "-".to_owned(), |link| link.display().to_string())
}

#[cfg(target_os = "linux")]
pub(super) fn cmdline(pgid: i32) -> String {
    fs::read(format!("/proc/{pgid}/cmdline"))
        .map(|bytes| {
            let text = String::from_utf8_lossy(&bytes).replace('\0', " ");
            text.chars().take(200).collect::<String>()
        })
        .unwrap_or_default()
}

#[cfg(not(target_os = "linux"))]
pub(super) fn namespace() -> String {
    "-".to_owned()
}

#[cfg(not(target_os = "linux"))]
pub(super) fn cmdline(_pgid: i32) -> String {
    String::new()
}

pub(super) fn start_time(pid: i32) -> Option<String> {
    procs::start_time(u32::try_from(pid).ok()?)
}
