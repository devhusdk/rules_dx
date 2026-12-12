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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Space {
    pub free: u64,
    pub total: u64,
}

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

#[cfg(unix)]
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

#[inline]
pub fn make_writable(path: &Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    #[cfg(unix)]
    let applied = {
        use std::os::unix::fs::PermissionsExt as _;
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | 0o700);
        std::fs::set_permissions(path, permissions).is_ok()
    };
    #[cfg(windows)]
    let applied = clear_readonly(path);
    if !applied && !metadata.is_dir() {
        return;
    }
    if metadata.is_dir() {
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            make_writable(&entry.path());
        }
    }
}

/// Sets mode 0755 on the file at `path`; a no-op on Windows.
#[inline]
pub fn set_executable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755));
    #[cfg(windows)]
    return {
        let _: &Path = path;
        Ok(())
    };
}

/// Sets mode 0755 when `executable`, else 0644, on an open file; a no-op on Windows.
#[inline]
pub fn set_file_executable(file: &std::fs::File, executable: bool) -> io::Result<()> {
    #[cfg(unix)]
    return file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(
        if executable { 0o755 } else { 0o644 },
    ));
    #[cfg(windows)]
    return {
        let _: (&std::fs::File, bool) = (file, executable);
        Ok(())
    };
}

/// Creates a symbolic link to a file; on Windows a file symlink, which may need privileges.
#[inline]
pub fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link);
}

/// Creates a symbolic link to a directory; on Windows a directory symlink, which may need privileges.
#[inline]
pub fn symlink_dir(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(target, link);
}

#[cfg(windows)]
fn clear_readonly(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_READONLY, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: wide is NUL-terminated and outlives the call.
    let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return false;
    }
    // SAFETY: wide is NUL-terminated and outlives the call.
    unsafe { SetFileAttributesW(wide.as_ptr(), attributes & !FILE_ATTRIBUTE_READONLY) != 0i32 }
}

#[cfg(unix)]
fn short<T>(value: T) -> io::Result<libc::c_short>
where
    libc::c_short: TryFrom<T, Error: Into<Box<dyn Error + Send + Sync>>>,
{
    libc::c_short::try_from(value).map_err(io::Error::other)
}
