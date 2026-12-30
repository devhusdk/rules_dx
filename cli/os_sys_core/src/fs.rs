#[cfg(unix)]
use core::error::Error;
#[cfg(unix)]
use core::mem;
#[cfg(unix)]
use rustix::fs;
use std::fs::File;
use std::io;
#[cfg(unix)]
use std::os::fd::{AsFd, AsRawFd as _, FromRawFd as _, RawFd};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION;

const OUTPUT_BASE_LOCK: &str = "lock";
const OUTPUT_BASE_OWNER: &str = "DO_NOT_BUILD_HERE";
const OUTPUT_BASE_REPOSITORIES: &str = "external";
const REMOVED_REPOSITORIES: &str = "external.removed";
const LOCK_ATTEMPTS: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Space {
    pub free: u64,
    pub total: u64,
}

#[cfg(unix)]
pub(crate) const fn usable_blocks(blocks: u64, free: u64, available: u64) -> u64 {
    blocks.saturating_sub(free.saturating_sub(available))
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
        total: usable_blocks(stat.f_blocks, stat.f_bfree, stat.f_bavail)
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

#[cfg(target_os = "linux")]
const NFS_MAGIC: u32 = 0x6969;
#[cfg(target_os = "linux")]
const SMB_MAGIC: u32 = 0x517B;
#[cfg(target_os = "linux")]
const CIFS_MAGIC: u32 = 0xFF53_4D42;
#[cfg(target_os = "linux")]
const SMB2_MAGIC: u32 = 0xFE53_4D42;
#[cfg(target_os = "linux")]
const FUSE_MAGIC: u32 = 0x6573_5546;
#[cfg(target_os = "linux")]
const CEPH_MAGIC: u32 = 0x00C3_6400;
#[cfg(target_os = "linux")]
const AFS_MAGIC: u32 = 0x5346_414F;
#[cfg(target_os = "linux")]
const KAFS_MAGIC: u32 = 0x6B41_4653;
#[cfg(target_os = "linux")]
const V9FS_MAGIC: u32 = 0x0102_1997;
#[cfg(target_os = "linux")]
const CODA_MAGIC: u32 = 0x7375_7245;
#[cfg(target_os = "linux")]
const NCP_MAGIC: u32 = 0x564C;
#[cfg(target_os = "linux")]
const GFS2_MAGIC: u32 = 0x0116_1970;
#[cfg(target_os = "linux")]
const OCFS2_MAGIC: u32 = 0x7461_636F;
#[cfg(target_os = "linux")]
const LUSTRE_MAGIC: u32 = 0x0BD0_0BD0;
#[cfg(target_os = "linux")]
const REMOTE_MAGICS: [u32; 14] = [
    NFS_MAGIC,
    SMB_MAGIC,
    CIFS_MAGIC,
    SMB2_MAGIC,
    FUSE_MAGIC,
    CEPH_MAGIC,
    AFS_MAGIC,
    KAFS_MAGIC,
    V9FS_MAGIC,
    CODA_MAGIC,
    NCP_MAGIC,
    GFS2_MAGIC,
    OCFS2_MAGIC,
    LUSTRE_MAGIC,
];

#[cfg(target_os = "linux")]
#[inline]
pub fn is_remote(dir: &Path) -> io::Result<bool> {
    let magic = u32::try_from(fs::statfs(dir)?.f_type & 0xFFFF_FFFF).map_err(io::Error::other)?;
    Ok(REMOTE_MAGICS.contains(&magic))
}

#[cfg(target_vendor = "apple")]
#[inline]
pub fn is_remote(dir: &Path) -> io::Result<bool> {
    let local = u32::try_from(libc::MNT_LOCAL).map_err(io::Error::other)?;
    Ok(fs::statfs(dir)?.f_flags & local == 0)
}

#[cfg(all(unix, not(target_os = "linux"), not(target_vendor = "apple")))]
#[inline]
pub fn is_remote(dir: &Path) -> io::Result<bool> {
    fs::statvfs(dir).map(|_| false)
}

#[cfg(windows)]
#[inline]
pub fn is_remote(dir: &Path) -> io::Result<bool> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
    const DRIVE_REMOTE: u32 = 4;

    let _exists = dir.metadata()?;
    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut volume = vec![0u16; wide.len().saturating_add(1).max(261)];
    let capacity = u32::try_from(volume.len()).map_err(io::Error::other)?;
    // SAFETY: wide is NUL-terminated and volume is a writable buffer of `capacity` u16s.
    let ok = unsafe { GetVolumePathNameW(wide.as_ptr(), volume.as_mut_ptr(), capacity) };
    if ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetVolumePathNameW succeeded, so volume holds a NUL-terminated root path.
    Ok(unsafe { GetDriveTypeW(volume.as_ptr()) } == DRIVE_REMOTE)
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
pub fn remove_install_base(
    dir: &Path,
    remove: impl FnOnce(&Path) -> io::Result<bool>,
) -> io::Result<bool> {
    remove_install_base_after_open(dir, remove, || {})
}

pub(crate) fn remove_install_base_after_open(
    dir: &Path,
    remove: impl FnOnce(&Path) -> io::Result<bool>,
    opened: impl FnMut(),
) -> io::Result<bool> {
    let mut name = dir.as_os_str().to_os_string();
    name.push(".lock");
    let lock = PathBuf::from(name);
    let held = match lock_current_file(&lock, opened) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        found => found?,
    };
    let Some(_held) = held else {
        return Ok(false);
    };
    // Why: a Bazel command that waits for the lock of an install that stays must not hold a deleted file.
    let removed = remove(dir)?;
    if removed && !dir.try_exists()? {
        remove_entry(&lock)?;
    }
    Ok(removed)
}

fn lock_current_file(path: &Path, mut opened: impl FnMut()) -> io::Result<Option<File>> {
    for _attempt in 0..LOCK_ATTEMPTS {
        let file = open_lock_file(path)?;
        opened();
        if !try_lock_exclusive(&file)? {
            return Ok(None);
        }
        if is_file_at(&file, path)? {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

fn open_lock_file(path: &Path) -> io::Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn is_file_at(file: &File, path: &Path) -> io::Result<bool> {
    match identity_at(path) {
        Ok(current) => Ok(current == identity(file)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(unix)]
fn identity(file: &File) -> io::Result<(u64, u64)> {
    file.metadata().map(|metadata| device_and_inode(&metadata))
}

#[cfg(unix)]
#[inline]
pub fn identity_at(path: &Path) -> io::Result<(u64, u64)> {
    std::fs::metadata(path).map(|metadata| device_and_inode(&metadata))
}

#[cfg(unix)]
fn device_and_inode(metadata: &std::fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt as _;
    (metadata.dev(), metadata.ino())
}

#[cfg(windows)]
fn identity(file: &File) -> io::Result<(u64, u64)> {
    handle_information(file).map(|info| (u64::from(info.dwVolumeSerialNumber), file_index(&info)))
}

#[cfg(windows)]
#[inline]
pub fn identity_at(path: &Path) -> io::Result<(u64, u64)> {
    identity(&open_attributes(path)?)
}

#[cfg(windows)]
fn open_attributes(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };

    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

#[inline]
pub fn lock_output_base(dir: &Path) -> io::Result<Option<File>> {
    let lock = open_lock_file(&dir.join(OUTPUT_BASE_LOCK))?;
    Ok(try_lock_exclusive(&lock)?.then_some(lock))
}

#[inline]
pub fn empty_output_base(
    dir: &Path,
    unused: impl FnOnce() -> bool,
    remove: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<bool> {
    if is_link(dir) {
        return Ok(false);
    }
    match lock_output_base(dir) {
        Ok(Some(_lock)) => {
            if !unused() {
                return Ok(false);
            }
            remove_contents(dir, remove).map(|()| true)
        }
        Ok(None) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn remove_contents(dir: &Path, remove: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    let mut emptied = set_repositories_aside(dir, &remove);
    let entries = std::fs::read_dir(dir).and_then(Iterator::collect::<io::Result<Vec<_>>>)?;
    for entry in entries {
        let name = entry.file_name();
        if [
            OUTPUT_BASE_LOCK,
            OUTPUT_BASE_OWNER,
            OUTPUT_BASE_REPOSITORIES,
        ]
        .iter()
        .any(|kept| name == *kept)
        {
            continue;
        }
        let path = entry.path();
        let removed = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove(&path)
        } else {
            remove_entry(&path)
        };
        emptied = emptied.and(removed);
    }
    emptied?;
    remove_entry(&dir.join(OUTPUT_BASE_OWNER))
}

fn set_repositories_aside(dir: &Path, remove: &impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    let removed = dir.join(REMOVED_REPOSITORIES);
    if removed.try_exists()? {
        remove(&removed)?;
    }
    match std::fs::rename(dir.join(OUTPUT_BASE_REPOSITORIES), &removed) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        renamed => renamed,
    }
}

#[inline]
pub fn remove_entry(path: &Path) -> io::Result<()> {
    let removed = std::fs::remove_file(path);
    #[cfg(windows)]
    let removed = removed.or_else(|error| std::fs::remove_dir(path).map_err(|_not_a_dir| error));
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        outcome => outcome,
    }
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
const SET_LOCK: libc::c_int = libc::F_OFD_SETLK;
#[cfg(all(unix, not(target_os = "linux"), not(target_vendor = "apple")))]
const SET_LOCK: libc::c_int = libc::F_SETLK;

#[cfg(unix)]
#[inline]
pub fn try_lock_exclusive(file: &File) -> io::Result<bool> {
    // SAFETY: a zeroed `flock` is a valid value; it already describes the whole file from offset 0.
    let mut lock: libc::flock = unsafe { mem::zeroed() };
    lock.l_type = short(libc::F_WRLCK)?;
    lock.l_whence = short(libc::SEEK_SET)?;
    // SAFETY: the fd is borrowed open for the call and `lock` is a valid `flock` that outlives it.
    let status = unsafe { libc::fcntl(file.as_raw_fd(), SET_LOCK, &raw const lock) };
    if status == 0i32 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EAGAIN | libc::EACCES) => Ok(false),
        _ => Err(error),
    }
}

#[cfg(unix)]
#[inline]
pub fn inherited(number: RawFd) -> io::Result<File> {
    // SAFETY: the call takes no pointer and reports EBADF for a number that is not open.
    let copy = unsafe { libc::fcntl(number, libc::F_DUPFD_CLOEXEC, 3i32) };
    if copy < 0i32 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fcntl` just opened `copy`, so nothing else owns it.
    Ok(unsafe { File::from_raw_fd(copy) })
}

#[cfg(windows)]
#[inline]
pub fn try_lock_exclusive(file: &File) -> io::Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(std::fs::TryLockError::WouldBlock) => Ok(false),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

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

#[inline]
#[must_use]
pub fn is_executable(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 != 0;
    #[cfg(windows)]
    return {
        let _: &std::fs::Metadata = metadata;
        false
    };
}

#[inline]
#[must_use]
pub fn inode(metadata: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::ino(metadata);
    #[cfg(windows)]
    return {
        let _: &std::fs::Metadata = metadata;
        0
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Change {
    pub ctime_nanos: u64,
    pub file_id: u64,
}

#[cfg(unix)]
#[inline]
pub fn change(path: &Path, metadata: &std::fs::Metadata) -> io::Result<Change> {
    use std::os::unix::fs::MetadataExt as _;
    let _: &Path = path;
    let seconds = u64::try_from(metadata.ctime()).map_err(io::Error::other)?;
    let nanos = u64::try_from(metadata.ctime_nsec()).map_err(io::Error::other)?;
    Ok(Change {
        ctime_nanos: seconds.saturating_mul(1_000_000_000).saturating_add(nanos),
        file_id: metadata.ino(),
    })
}

#[cfg(windows)]
#[inline]
pub fn change(path: &Path, metadata: &std::fs::Metadata) -> io::Result<Change> {
    use core::mem;
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx,
    };
    const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

    let _: &std::fs::Metadata = metadata;
    let file = open_attributes(path)?;
    let handle = file.as_raw_handle();
    let size = u32::try_from(size_of::<FILE_BASIC_INFO>()).map_err(io::Error::other)?;
    // SAFETY: FILE_BASIC_INFO is plain integers, so all zeroes is a valid value.
    let mut basic: FILE_BASIC_INFO = unsafe { mem::zeroed() };
    // SAFETY: handle stays open while file lives and basic is a writable FILE_BASIC_INFO of size bytes.
    let basic_ok = unsafe {
        GetFileInformationByHandleEx(handle, FileBasicInfo, (&raw mut basic).cast(), size)
    };
    if basic_ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    let info = handle_information(&file)?;
    let ticks = u64::try_from(basic.ChangeTime).map_err(io::Error::other)?;
    Ok(Change {
        ctime_nanos: ticks.saturating_sub(UNIX_EPOCH_TICKS).saturating_mul(100),
        file_id: file_index(&info),
    })
}

#[cfg(windows)]
fn handle_information(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle;

    // SAFETY: BY_HANDLE_FILE_INFORMATION is plain integers, so all zeroes is a valid value.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { core::mem::zeroed() };
    // SAFETY: the handle stays open while file lives and info is a writable BY_HANDLE_FILE_INFORMATION.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) };
    if ok == 0i32 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

#[cfg(windows)]
fn file_index(info: &BY_HANDLE_FILE_INFORMATION) -> u64 {
    (u64::from(info.nFileIndexHigh) << 32u32) | u64::from(info.nFileIndexLow)
}

#[inline]
pub fn set_file_executable(file: &File, executable: bool) -> io::Result<()> {
    #[cfg(unix)]
    return file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(
        if executable { 0o755 } else { 0o644 },
    ));
    #[cfg(windows)]
    return {
        let _: (&File, bool) = (file, executable);
        Ok(())
    };
}

#[inline]
pub fn link_file(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::fs::hard_link(target, link).or_else(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            Err(error)
        } else {
            std::fs::copy(target, link).map(drop)
        }
    });
}

#[inline]
pub fn link_dir(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return junction::create(target, link);
}

#[inline]
pub fn link_entry(target: &Path, link: &Path) -> io::Result<()> {
    if target.is_dir() {
        link_dir(target, link)
    } else {
        link_file(target, link)
    }
}

#[inline]
#[must_use]
pub fn is_link(path: &Path) -> bool {
    #[cfg(unix)]
    return std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink());
    #[cfg(windows)]
    return junction::is_link(path);
}

#[cfg(windows)]
mod junction {
    use std::fs::{self, OpenOptions};
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use std::os::windows::io::AsRawHandle as _;
    use std::path::Path;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
    use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;

    const HEADER_LEN: usize = 8;
    const MOUNT_POINT_FIELDS_LEN: usize = 8;
    const MAX_REPARSE_DATA_LEN: usize = 16 * 1024 - HEADER_LEN;

    pub(super) fn is_link(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|meta| {
            meta.file_type().is_symlink()
                || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                    && fs::read_link(path).is_ok())
        })
    }

    pub(super) fn create(target: &Path, link: &Path) -> io::Result<()> {
        let absolute = if target.is_relative() {
            link.parent()
                .map_or_else(|| target.to_path_buf(), |parent| parent.join(target))
        } else {
            target.to_path_buf()
        };
        let absolute = std::path::absolute(absolute)?;
        let buffer = mount_point_buffer(&absolute)?;
        fs::DirBuilder::new().create(link)?;
        let result = set_reparse_point(link, &buffer);
        if result.is_err() {
            drop(fs::remove_dir(link));
        }
        result
    }

    fn mount_point_buffer(absolute: &Path) -> io::Result<Vec<u8>> {
        let full: Vec<u16> = absolute.as_os_str().encode_wide().collect();
        let verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
        let print = full.strip_prefix(verbatim.as_slice()).unwrap_or(&full);
        let substitute: Vec<u16> = r"\??\"
            .encode_utf16()
            .chain(print.iter().copied())
            .collect();
        let substitute_bytes = substitute.len() * 2;
        let print_bytes = print.len() * 2;
        let data_len = MOUNT_POINT_FIELDS_LEN + substitute_bytes + 2 + print_bytes + 2;
        if data_len > MAX_REPARSE_DATA_LEN {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "junction target path is too long",
            ));
        }
        let field = |value: usize| u16::try_from(value).map_err(io::Error::other);
        let mut buffer = Vec::with_capacity(HEADER_LEN + data_len);
        buffer.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
        buffer.extend_from_slice(&field(data_len)?.to_le_bytes());
        buffer.extend_from_slice(&0u16.to_le_bytes());
        buffer.extend_from_slice(&0u16.to_le_bytes());
        buffer.extend_from_slice(&field(substitute_bytes)?.to_le_bytes());
        buffer.extend_from_slice(&field(substitute_bytes + 2)?.to_le_bytes());
        buffer.extend_from_slice(&field(print_bytes)?.to_le_bytes());
        for unit in substitute
            .iter()
            .chain([&0])
            .chain(print.iter())
            .chain([&0])
        {
            buffer.extend_from_slice(&unit.to_le_bytes());
        }
        Ok(buffer)
    }

    fn set_reparse_point(link: &Path, buffer: &[u8]) -> io::Result<()> {
        let directory = OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(link)?;
        let length = u32::try_from(buffer.len()).map_err(io::Error::other)?;
        let mut returned = 0_u32;
        // SAFETY: the handle is open for the call, buffer holds length initialized bytes, and no output buffer or overlapped is used.
        let ok = unsafe {
            DeviceIoControl(
                directory.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buffer.as_ptr().cast(),
                length,
                core::ptr::null_mut(),
                0,
                &raw mut returned,
                core::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(unix)]
fn short<T>(value: T) -> io::Result<libc::c_short>
where
    libc::c_short: TryFrom<T, Error: Into<Box<dyn Error + Send + Sync>>>,
{
    libc::c_short::try_from(value).map_err(io::Error::other)
}
