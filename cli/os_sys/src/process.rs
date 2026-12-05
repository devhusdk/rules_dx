#![expect(
    unsafe_code,
    reason = "getpgrp, getpgid and getsid may return 0, which rustix cannot represent, and rustix has no rt_sigqueueinfo"
)]

#[cfg(target_os = "linux")]
use core::mem;
#[cfg(any(target_os = "linux", target_os = "android"))]
use core::str;
use rustix::io::Errno;
use rustix::process;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, WaitOptions};
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::fs;
use std::io;

/// The `SIGCONT` constant.
pub const SIGCONT: i32 = libc::SIGCONT;
/// The `SIGHUP` constant.
pub const SIGHUP: i32 = libc::SIGHUP;
/// The `SIGINT` constant.
pub const SIGINT: i32 = libc::SIGINT;
/// The `SIGKILL` constant.
pub const SIGKILL: i32 = libc::SIGKILL;
/// The `SIGSTOP` constant.
pub const SIGSTOP: i32 = libc::SIGSTOP;
/// The `SIGTERM` constant.
pub const SIGTERM: i32 = libc::SIGTERM;
/// The `SIGTSTP` constant.
pub const SIGTSTP: i32 = libc::SIGTSTP;
/// The `SIGTTIN` constant.
pub const SIGTTIN: i32 = libc::SIGTTIN;
/// The `SIGTTOU` constant.
pub const SIGTTOU: i32 = libc::SIGTTOU;
/// The `SIGUSR1` constant.
pub const SIGUSR1: i32 = libc::SIGUSR1;

/// The `Presence` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Presence {
    /// The `Missing` variant.
    Missing,
    /// The `NotPermitted` variant.
    NotPermitted,
    /// The `Reachable` variant.
    Reachable,
    /// The `Unknown` variant.
    Unknown,
}

fn pid(raw: i32) -> io::Result<Pid> {
    Pid::from_raw(raw).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
}

fn signal_of(signo: i32) -> io::Result<Signal> {
    Signal::from_named_raw(signo).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
}

/// The `signal` function.
///
/// # Errors
/// Returns an error when the operation fails.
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

/// The `probe` function.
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

/// The `own_group` function.
#[must_use]
#[inline]
pub fn own_group() -> i32 {
    // SAFETY: getpgrp has no preconditions and cannot fail.
    unsafe { libc::getpgrp() }
}

/// The `own_session` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn own_session() -> io::Result<i32> {
    // SAFETY: getsid takes a plain pid; 0 names the calling process.
    id_result(unsafe { libc::getsid(0) })
}

/// The `group_of` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn group_of(target: i32) -> io::Result<i32> {
    let raw = pid(target)?.as_raw_nonzero().get();
    // SAFETY: getpgid takes a plain pid and has no memory preconditions.
    id_result(unsafe { libc::getpgid(raw) })
}

/// The `user_id` function.
#[must_use]
#[inline]
pub fn user_id() -> u32 {
    process::getuid().as_raw()
}

/// The `effective_user_id` function.
#[must_use]
#[inline]
pub fn effective_user_id() -> u32 {
    process::geteuid().as_raw()
}

/// Whether a process with these effective and real user ids acts for the user `own`, as a `sudo` that user started does.
#[must_use]
#[inline]
pub fn acts_for(effective: u32, real: Option<u32>, own: u32) -> bool {
    effective == own || real == Some(own)
}

/// The `set_group` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn set_group(target: i32, group: i32) -> io::Result<()> {
    process::setpgid(Some(pid(target)?), Some(pid(group)?))?;
    Ok(())
}

/// The `stopped_by` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn stopped_by(child: i32) -> io::Result<Option<i32>> {
    let status = process::waitid(
        WaitId::Pid(pid(child)?),
        WaitIdOptions::STOPPED | WaitIdOptions::NOHANG,
    )?;
    Ok(status.and_then(|stopped| stopped.stopping_signal()))
}

/// The `await_stop` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn await_stop(child: i32) -> io::Result<Option<i32>> {
    let status = process::waitid(WaitId::Pid(pid(child)?), WaitIdOptions::STOPPED)?;
    Ok(status.and_then(|stopped| stopped.stopping_signal()))
}

/// The `await_exit_unreaped` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn await_exit_unreaped(child: i32) -> io::Result<()> {
    let _unused1 = process::waitid(
        WaitId::Pid(pid(child)?),
        WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
    )?;
    Ok(())
}

/// The `reap` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn reap(child: i32) -> io::Result<()> {
    let _unused2 = process::waitpid(Some(pid(child)?), WaitOptions::empty())?;
    Ok(())
}

/// The `stop_self` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn stop_self() -> io::Result<()> {
    process::kill_process(process::getpid(), Signal::TSTP)?;
    Ok(())
}

/// The `queue_unattributed` function.
///
/// # Errors
/// Returns an error when the operation fails.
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

/// The `die_with_parent` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[inline]
pub fn die_with_parent(signo: i32) -> io::Result<()> {
    process::set_parent_process_death_signal(Some(signal_of(signo)?))?;
    Ok(())
}

/// The `stat_start` function.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[must_use]
#[inline]
pub fn stat_start(stat: &[u8]) -> Option<&[u8]> {
    let close = stat.iter().rposition(|&byte| byte == b')')?;
    stat.get(close.saturating_add(1)..)?
        .split(u8::is_ascii_whitespace)
        .filter(|field| !field.is_empty())
        .nth(19)
}

/// The `start_time` function.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[must_use]
#[inline]
pub fn start_time(pid: u32) -> Option<String> {
    let stat = fs::read(format!("/proc/{pid}/stat")).ok()?;
    stat_start(&stat)
        .and_then(|start| str::from_utf8(start).ok())
        .map(str::to_owned)
}

/// The `start_time` function.
#[cfg(target_os = "macos")]
#[must_use]
#[inline]
pub fn start_time(pid: u32) -> Option<String> {
    use crate::macos::start_timeval;
    let (secs, micros) = start_timeval(i32::try_from(pid).ok()?)?;
    Some(format!("{secs}.{micros:06}"))
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod process_tests;
