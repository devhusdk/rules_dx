#![expect(
    unsafe_code,
    reason = "tcgetpgrp may return 0, which rustix's non-zero Pid cannot hold"
)]

use crate::signals::Blocked;
use alloc::ffi::CString;
use rustix::io::FdFlags;
use rustix::process::Pid;
use rustix::pty;
use rustix::termios;
use std::io;
use std::os::fd::{AsFd, AsRawFd as _, OwnedFd};

/// The `foreground_group` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn foreground_group<Fd>(tty: Fd) -> io::Result<i32>
where
    Fd: AsFd,
{
    // SAFETY: the descriptor is borrowed open for the call and tcgetpgrp has no memory preconditions.
    let group = unsafe { libc::tcgetpgrp(tty.as_fd().as_raw_fd()) };
    if group < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(group)
    }
}

/// The `set_foreground_group` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn set_foreground_group<Fd>(tty: Fd, group: i32) -> io::Result<()>
where
    Fd: AsFd,
{
    let target =
        Pid::from_raw(group).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let _blocked = Blocked::new(&[libc::SIGTTOU]);
    termios::tcsetpgrp(tty, target)?;
    Ok(())
}

/// The `columns` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn columns<Fd>(fd: Fd) -> io::Result<u16>
where
    Fd: AsFd,
{
    Ok(termios::tcgetwinsize(fd)?.ws_col)
}

/// The `open_pty` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn open_pty() -> io::Result<(OwnedFd, CString)> {
    use rustix::io::fcntl_setfd;
    use rustix::pty::OpenptFlags;
    let master = pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    fcntl_setfd(&master, FdFlags::CLOEXEC)?;
    pty::grantpt(&master)?;
    pty::unlockpt(&master)?;
    let slave = pty::ptsname(&master, Vec::new())?;
    Ok((master, slave))
}
