use dx_os_sys::nt;
use dx_os_sys::win32::{self, Access, ProcessEntry};
use std::io;
use std::os::windows::io::AsHandle as _;

const ERROR_ACCESS_DENIED: i32 = 5;

#[must_use]
pub fn pid_alive(pid: u32) -> bool {
    match win32::open(pid, Access::Wait) {
        Ok(process) => win32::is_running(process.as_handle()).unwrap_or(false),
        Err(err) => err.raw_os_error() == Some(ERROR_ACCESS_DENIED),
    }
}

#[must_use]
pub fn hidden(pid: u32) -> bool {
    let read =
        win32::open(pid, Access::Query).and_then(|process| nt::command_line(process.as_handle()));
    read.is_err() && pid_alive(pid)
}

#[must_use]
pub fn start_time(pid: u32) -> Option<String> {
    let process = win32::open(pid, Access::Query).ok()?;
    win32::creation_time(process.as_handle())
        .ok()
        .map(|ticks| ticks.to_string())
}

#[must_use]
pub fn boot_id() -> Option<String> {
    None
}

#[must_use]
pub fn process_table() -> Vec<(u32, u32, String)> {
    win32::processes()
        .unwrap_or_default()
        .into_iter()
        .map(|entry| (entry.pid, entry.parent, entry.exe))
        .collect()
}

pub fn command_lines() -> io::Result<Vec<ProcessInfo>> {
    command_lines_of(win32::processes())
}

pub(crate) fn command_lines_of(
    listed: io::Result<Vec<ProcessEntry>>,
) -> io::Result<Vec<ProcessInfo>> {
    let mut infos = Vec::new();
    for entry in listed? {
        let Ok(process) = win32::open(entry.pid, Access::Query) else {
            continue;
        };
        let Ok(command_line) = nt::command_line(process.as_handle()) else {
            continue; // LCOV_EXCL_LINE - reason: a process that exits while it is queried, issue: 8104
        };
        infos.push(ProcessInfo {
            command_line,
            pid: entry.pid,
            rss_bytes: win32::working_set_bytes(process.as_handle()).unwrap_or(0),
        });
    }
    Ok(infos)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub command_line: String,
    pub pid: u32,
    pub rss_bytes: u64,
}
