#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use std::process::{Command, Stdio};

#[cfg(target_os = "macos")]
use dx_os_sys::macos;
use dx_os_sys::process::{self, Presence};
#[cfg(target_os = "linux")]
use std::fs;

/// The command lines of the running processes, as pid and text.
#[cfg(target_os = "linux")]
#[inline]
#[must_use]
pub fn command_line_table() -> Vec<(u32, String)> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_string_lossy().parse::<u32>().ok())
        .filter_map(|pid| {
            let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
            Some((pid, String::from_utf8_lossy(&cmdline).into_owned()))
        })
        .collect()
}

/// The command lines of the running processes, as pid and text.
#[cfg(target_os = "macos")]
#[inline]
#[must_use]
pub fn command_line_table() -> Vec<(u32, String)> {
    macos::all_pids()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|pid| {
            let args = parse_procargs(&macos::procargs(pid)?)?;
            Some((u32::try_from(pid).ok()?, args))
        })
        .collect()
}

/// The command lines of the running processes, as pid and text.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[inline]
#[must_use]
pub const fn command_line_table() -> Vec<(u32, String)> {
    Vec::new()
}

/// The boot id of this machine.
#[cfg(target_os = "linux")]
#[inline]
#[must_use]
pub fn boot_id() -> Option<String> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// The boot id of this machine.
#[cfg(not(target_os = "linux"))]
#[inline]
#[must_use]
pub const fn boot_id() -> Option<String> {
    None
}

/// The parent pid and the name of process `pid`.
#[cfg(target_os = "linux")]
#[inline]
#[must_use]
pub fn parent_and_name(pid: u32) -> Option<(u32, String)> {
    parse_stat_parent(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// The parent pid and the name of process `pid`.
#[cfg(target_os = "macos")]
#[inline]
#[must_use]
pub fn parent_and_name(pid: u32) -> Option<(u32, String)> {
    macos::parent_and_name(i32::try_from(pid).ok()?)
}

/// The parent pid and the name of process `pid`.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[inline]
#[must_use]
pub const fn parent_and_name(_pid: u32) -> Option<(u32, String)> {
    None
}

/// The command line in a macOS process argument buffer.
#[inline]
#[must_use]
pub fn parse_procargs(buffer: &[u8]) -> Option<String> {
    let (count_bytes, tail) = buffer.split_first_chunk::<4>()?;
    let argc = usize::try_from(i32::from_ne_bytes(*count_bytes)).ok()?;
    let after_path = tail.iter().position(|byte| *byte == 0)?;
    let from_path = tail.get(after_path..)?;
    let start = from_path.iter().position(|byte| *byte != 0)?;
    let words = from_path
        .get(start..)?
        .split(|byte| *byte == 0)
        .take(argc)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>();
    (words.len() == argc).then(|| words.join("\0"))
}

/// The parent pid and the name in the text of `/proc/<pid>/stat`.
#[inline]
#[must_use]
pub fn parse_stat_parent(stat: &str) -> Option<(u32, String)> {
    let (head, rest) = stat.rsplit_once(')')?;
    let (_, name) = head.split_once('(')?;
    let parent = rest.split_whitespace().nth(1)?.parse().ok()?;
    Some((parent, name.to_owned()))
}

/// True when process `pid` exists.
#[inline]
#[must_use]
pub fn pid_alive(pid: u32) -> bool {
    let Ok(signed) = i32::try_from(pid) else {
        return false;
    };
    matches!(
        process::probe(signed),
        Presence::Reachable | Presence::NotPermitted
    )
}

/// The start time of process `pid` as one word.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[inline]
#[must_use]
pub fn start_time(pid: u32) -> Option<String> {
    process::start_time(pid)
}

/// The start time of process `pid` as one word.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[inline]
#[must_use]
pub fn start_time(pid: u32) -> Option<String> {
    let output = start_time_command(pid).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let joined = text.split_whitespace().collect::<Vec<_>>().join("_");
    (!joined.is_empty()).then_some(joined)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn start_time_command(pid: u32) -> Command {
    let mut command = Command::new("ps");
    let _: &mut Command = command
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// True when process `pid` is a zombie.
#[cfg(target_os = "linux")]
#[inline]
#[must_use]
pub fn zombie(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'))
    })
}

/// True when process `pid` is a zombie.
#[cfg(target_os = "macos")]
#[inline]
#[must_use]
pub fn zombie(pid: u32) -> bool {
    macos::zombie(pid)
}

/// True when process `pid` is a zombie.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[inline]
#[must_use]
pub const fn zombie(_pid: u32) -> bool {
    false
}
