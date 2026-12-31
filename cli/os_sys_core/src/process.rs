#[cfg(target_os = "linux")]
use core::mem;
#[cfg(target_os = "linux")]
use core::str;
#[cfg(unix)]
use core::time::Duration;
use rustix::fs::Mode;
use rustix::io::Errno;
use rustix::process;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, WaitOptions};
#[cfg(target_os = "linux")]
use std::fs;
use std::io;

pub const SIGCONT: i32 = libc::SIGCONT;
pub const SIGHUP: i32 = libc::SIGHUP;
pub const SIGINT: i32 = libc::SIGINT;
pub const SIGKILL: i32 = libc::SIGKILL;
pub const SIGQUIT: i32 = libc::SIGQUIT;
pub const SIGSTOP: i32 = libc::SIGSTOP;
pub const SIGTERM: i32 = libc::SIGTERM;
pub const SIGTSTP: i32 = libc::SIGTSTP;
pub const SIGTTIN: i32 = libc::SIGTTIN;
pub const SIGTTOU: i32 = libc::SIGTTOU;
pub const SIGUSR1: i32 = libc::SIGUSR1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Presence {
    Missing,
    NotPermitted,
    Reachable,
    Unknown,
}

fn pid(raw: i32) -> io::Result<Pid> {
    Pid::from_raw(raw).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
}

fn signal_of(signo: i32) -> io::Result<Signal> {
    Signal::from_named_raw(signo).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
}

#[inline]
pub fn signal(target: i32, signo: i32) -> io::Result<()> {
    let sig = signal_of(signo)?;
    if target < 0i32 {
        process::kill_process_group(pid(target.saturating_neg())?, sig)?;
    } else {
        process::kill_process(pid(target)?, sig)?;
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn probe(target: i32) -> Presence {
    let probed = if target < 0i32 {
        Pid::from_raw(target.saturating_neg()).map(process::test_kill_process_group)
    } else {
        Pid::from_raw(target).map(process::test_kill_process)
    };
    match probed {
        Some(Ok(())) => Presence::Reachable,
        Some(Err(Errno::PERM)) => Presence::NotPermitted,
        Some(Err(Errno::SRCH)) => Presence::Missing,
        Some(Err(_)) | None => Presence::Unknown,
    }
}

fn id_result(id: libc::pid_t) -> io::Result<i32> {
    if id < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(id)
    }
}

#[must_use]
#[inline]
pub fn own_group() -> i32 {
    // SAFETY: getpgrp has no preconditions and cannot fail.
    unsafe { libc::getpgrp() }
}

#[inline]
pub fn owner_only_files() {
    let _previous = process::umask(Mode::RWXG | Mode::RWXO);
}

#[inline]
pub fn own_session() -> io::Result<i32> {
    // SAFETY: getsid takes a plain pid; 0 names the calling process.
    id_result(unsafe { libc::getsid(0) })
}

#[inline]
pub fn group_of(target: i32) -> io::Result<i32> {
    let raw = pid(target)?.as_raw_nonzero().get();
    // SAFETY: getpgid takes a plain pid and has no memory preconditions.
    id_result(unsafe { libc::getpgid(raw) })
}

#[must_use]
#[inline]
pub fn user_id() -> u32 {
    process::getuid().as_raw()
}

#[must_use]
#[inline]
pub fn effective_user_id() -> u32 {
    process::geteuid().as_raw()
}

#[must_use]
#[inline]
pub fn acts_for(effective: u32, real: Option<u32>, own: u32) -> bool {
    effective == own || real == Some(own)
}

#[inline]
pub fn set_group(target: i32, group: i32) -> io::Result<()> {
    process::setpgid(Some(pid(target)?), Some(pid(group)?))?;
    Ok(())
}

#[inline]
pub fn stopped_by(child: i32) -> io::Result<Option<i32>> {
    let status = process::waitid(
        WaitId::Pid(pid(child)?),
        WaitIdOptions::STOPPED | WaitIdOptions::NOHANG,
    )?;
    Ok(status.and_then(|stopped| stopped.stopping_signal()))
}

#[inline]
pub fn await_stop(child: i32) -> io::Result<Option<i32>> {
    let status = process::waitid(WaitId::Pid(pid(child)?), WaitIdOptions::STOPPED)?;
    Ok(status.and_then(|stopped| stopped.stopping_signal()))
}

#[inline]
pub fn await_exit_unreaped(child: i32) -> io::Result<()> {
    let _unused1 = process::waitid(
        WaitId::Pid(pid(child)?),
        WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
    )?;
    Ok(())
}

#[inline]
pub fn reap(child: i32) -> io::Result<()> {
    let _unused2 = process::waitpid(Some(pid(child)?), WaitOptions::empty())?;
    Ok(())
}

#[inline]
pub fn stop_self() -> io::Result<()> {
    process::kill_process(process::getpid(), Signal::TSTP)?;
    Ok(())
}

#[cfg(target_os = "linux")]
#[inline]
pub fn queue_unattributed(target: i32, signo: i32) -> io::Result<()> {
    let raw = pid(target)?.as_raw_nonzero().get();
    // SAFETY: siginfo_t is plain C data for which all-zero is valid.
    let mut info: libc::siginfo_t = unsafe { mem::zeroed() };
    info.si_signo = signo;
    info.si_code = libc::SI_QUEUE;
    // SAFETY: info outlives the call and is the siginfo_t that rt_sigqueueinfo reads.
    let status = unsafe { libc::syscall(libc::SYS_rt_sigqueueinfo, raw, signo, &raw const info) };
    if status < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
#[inline]
pub fn die_with_parent(signo: i32) -> io::Result<()> {
    process::set_parent_process_death_signal(Some(signal_of(signo)?))?;
    Ok(())
}

#[cfg(target_os = "linux")]
#[must_use]
#[inline]
pub fn stat_start(stat: &[u8]) -> Option<&[u8]> {
    stat_fields(stat)?.nth(19)
}

#[cfg(target_os = "linux")]
fn stat_fields(stat: &[u8]) -> Option<impl Iterator<Item = &[u8]>> {
    let close = stat.iter().rposition(|&byte| byte == b')')?;
    let fields = stat.get(close.saturating_add(1)..)?;
    Some(
        fields
            .split(u8::is_ascii_whitespace)
            .filter(|field| !field.is_empty()),
    )
}

#[cfg(target_os = "linux")]
fn stat_cpu_ticks(stat: &[u8]) -> Option<u64> {
    let times: Vec<u64> = stat_fields(stat)?
        .skip(11)
        .take(4)
        .map(|field| str::from_utf8(field).ok()?.parse().ok())
        .collect::<Option<_>>()?;
    (times.len() == 4).then(|| times.iter().copied().fold(0, u64::saturating_add))
}

#[cfg(target_os = "linux")]
fn ended(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::NotFound || err.raw_os_error() == Some(libc::ESRCH)
}

#[cfg(target_os = "linux")]
#[inline]
pub fn group_cpu_time(pgid: i32) -> io::Result<Duration> {
    let mut ticks = 0u64;
    for listed in fs::read_dir("/proc")? {
        let entry = listed?;
        let Some(member) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
            .filter(|&member| group_of(member).is_ok_and(|group| group == pgid))
        else {
            continue;
        };
        let stat = match fs::read(format!("/proc/{member}/stat")) {
            Err(err) if ended(&err) => continue,
            read => read?,
        };
        let used = stat_cpu_ticks(&stat)
            .ok_or_else(|| io::Error::other(format!("/proc/{member}/stat has no CPU times")))?;
        ticks = ticks.saturating_add(used);
    }
    // SAFETY: sysconf takes a plain name and has no memory preconditions.
    let per_second = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) })
        .ok()
        .filter(|&rate| rate > 0)
        .ok_or_else(|| io::Error::other("the clock tick rate is unknown"))?;
    let millis = ticks.saturating_mul(1000) / per_second;
    Ok(Duration::from_millis(millis))
}

// Why: the unit in which macOS counts CPU time is not verified, so no CPU time is reported there.
#[cfg(all(unix, not(target_os = "linux")))]
#[inline]
pub const fn group_cpu_time(_pgid: i32) -> io::Result<Duration> {
    Ok(Duration::ZERO)
}

#[cfg(target_os = "linux")]
fn stat_is_zombie(stat: &[u8]) -> bool {
    stat_fields(stat).is_some_and(|mut fields| {
        fields.next() == Some(b"Z") && matches!(fields.nth(16), Some(b"0" | b"1"))
    })
}

#[cfg(target_os = "linux")]
#[must_use]
#[inline]
pub fn zombie(pid: u32) -> bool {
    fs::read(format!("/proc/{pid}/stat")).is_ok_and(|stat| stat_is_zombie(&stat))
}

#[cfg(target_os = "linux")]
fn zombies_of_ended_group(pgid: i32) -> Option<Vec<u32>> {
    let mut zombies = Vec::new();
    for entry in fs::read_dir("/proc").ok()?.flatten() {
        let Some(member) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<i32>().ok())
            .filter(|&member| group_of(member).is_ok_and(|group| group == pgid))
            .and_then(|member| u32::try_from(member).ok())
        else {
            continue;
        };
        if !zombie(member) {
            return None;
        }
        zombies.push(member);
    }
    Some(zombies)
}

#[cfg(target_os = "linux")]
fn only_zombies(pgid: i32) -> bool {
    let Some(first) = zombies_of_ended_group(pgid).filter(|zombies| !zombies.is_empty()) else {
        return false;
    };
    zombies_of_ended_group(pgid)
        .is_some_and(|second| second.iter().all(|member| first.contains(member)))
}

#[cfg(not(target_os = "linux"))]
const fn only_zombies(_pgid: i32) -> bool {
    false
}

#[must_use]
#[inline]
pub fn group_running(pgid: i32) -> bool {
    pgid > 1i32 && probe(pgid.saturating_neg()) == Presence::Reachable && !only_zombies(pgid)
}

#[cfg(target_os = "linux")]
#[must_use]
#[inline]
pub fn start_time(pid: u32) -> Option<String> {
    let stat = fs::read(format!("/proc/{pid}/stat")).ok()?;
    stat_start(&stat)
        .and_then(|start| str::from_utf8(start).ok())
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
#[must_use]
#[inline]
pub fn start_time(pid: u32) -> Option<String> {
    use crate::sysctl::start_timeval;
    let (secs, micros) = start_timeval(i32::try_from(pid).ok()?)?;
    Some(format!("{secs}.{micros:06}"))
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod process_tests;
