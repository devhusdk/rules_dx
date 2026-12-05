#![cfg_attr(
    windows,
    expect(unsafe_code, reason = "GetDiskFreeSpaceExW has no safe std API")
)]

#[cfg(unix)]
use core::error::Error;
#[cfg(unix)]
use core::mem;
#[cfg(unix)]
use rustix::fs;
use std::io;
#[cfg(unix)]
use std::os::fd::{AsFd, AsRawFd as _};
use std::path::Path;

/// The `Space` struct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Space {
    /// The `free` field.
    pub free: u64,
    /// The `total` field.
    pub total: u64,
}

/// The `space` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[cfg(unix)]
#[inline]
pub fn space(dir: &Path) -> io::Result<Space> {
    let stat = fs::statvfs(dir)?;
    let overflow = || io::Error::other(format!("statvfs of {} overflows u64", dir.display()));
    Ok(Space {
        free: stat
            .f_bavail
            .checked_mul(stat.f_frsize)
            .ok_or_else(overflow)?,
        total: stat
            .f_blocks
            .checked_mul(stat.f_frsize)
            .ok_or_else(overflow)?,
    })
}

/// The `space` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[cfg(windows)]
#[inline]
pub fn space(dir: &Path) -> io::Result<Space> {
    use core::ptr;
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    if !matches!(wide.last(), Some(&last) if last == u16::from(b'\\') || last == u16::from(b'/')) {
        wide.push(u16::from(b'\\'));
    }
    wide.push(0);
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: wide is NUL-terminated and both outputs are writable u64s; the third may be null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &raw mut free,
            &raw mut total,
            ptr::null_mut(),
        )
    };
    if ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    Ok(Space { free, total })
}

/// The `write_locked` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[cfg(unix)]
#[expect(
    unsafe_code,
    reason = "rustix fcntl_getlk debug-asserts a non-negative l_pid, and Linux reports -1 for OFD locks"
)]
#[inline]
pub fn write_locked<Fd>(file: Fd) -> io::Result<bool>
where
    Fd: AsFd,
{
    // SAFETY: a zeroed `flock` is a valid value; it already describes the whole file from offset 0.
    let mut lock: libc::flock = unsafe { mem::zeroed() };
    lock.l_type = short(libc::F_WRLCK)?;
    lock.l_whence = short(libc::SEEK_SET)?;
    // SAFETY: the fd is borrowed open for the call and `lock` is a valid, exclusively borrowed `flock`.
    let status = unsafe { libc::fcntl(file.as_fd().as_raw_fd(), libc::F_GETLK, &raw mut lock) };
    if status != 0i32 {
        return Err(io::Error::last_os_error());
    }
    Ok(lock.l_type != short(libc::F_UNLCK)?)
}

#[cfg(unix)]
fn short<T>(value: T) -> io::Result<libc::c_short>
where
    libc::c_short: TryFrom<T, Error: Into<Box<dyn Error + Send + Sync>>>,
{
    libc::c_short::try_from(value).map_err(io::Error::other)
}
