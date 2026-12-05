#![expect(
    unsafe_code,
    reason = "sysctl, proc_listallpids, proc_pidinfo and proc_pidfdinfo have no safe std or rustix API"
)]

use core::ffi::CStr;
use core::mem::MaybeUninit;
use core::ptr;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt as _;
use std::path::PathBuf;

use crate::errno;
use crate::process::{acts_for, effective_user_id};

const KINFO_PROC_SIZE: usize = 648;

const KINFO_PROC_P_STAT: usize = 36;

const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;

const FD_SLACK: usize = 16;

const PID_SLACK: usize = 64;

/// Why the kernel did not report a process's paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unread {
    /// The process belongs to another user, with this effective user and group id.
    Foreign {
        /// The effective group id.
        gid: u32,
        /// The effective user id.
        uid: u32,
    },
    /// The process exited.
    Gone,
    /// Any other failure, so the caller cannot tell what the process holds.
    Unknown,
}

#[repr(C)]
struct VnodeFdInfoWithPath {
    pfi: [u64; 3],
    pvip: libc::vnode_info_path,
}

const _: () = assert!(
    size_of::<VnodeFdInfoWithPath>() == 1200,
    "vnode_fdinfowithpath is 1200 bytes"
);

fn sysctl_into(mib: &mut [libc::c_int], buffer: &mut [u8]) -> Option<usize> {
    let depth = libc::c_uint::try_from(mib.len()).ok()?;
    let mut len = buffer.len();
    // SAFETY: `buffer` is writable for `len` bytes and `mib` names a read-only query of `depth` levels.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            depth,
            buffer.as_mut_ptr().cast(),
            &raw mut len,
            ptr::null_mut(),
            0,
        )
    };
    (rc == 0).then_some(len)
}

/// The `start_timeval` function.
#[must_use]
#[inline]
pub fn start_timeval(pid: libc::pid_t) -> Option<(i64, i64)> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut bytes = [0u8; KINFO_PROC_SIZE];
    let len = sysctl_into(&mut mib, &mut bytes)?;
    if len < 16 {
        return None;
    }
    let secs = i64::from_ne_bytes(bytes.get(..8)?.try_into().ok()?);
    let micros = i64::from(i32::from_ne_bytes(bytes.get(8..12)?.try_into().ok()?));
    (secs != 0 || micros != 0).then_some((secs, micros))
}

/// The `zombie` function.
#[must_use]
#[inline]
pub fn zombie(pid: u32) -> bool {
    let Ok(raw) = libc::c_int::try_from(pid) else {
        return false;
    };
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, raw];
    let mut info = [0u8; KINFO_PROC_SIZE];
    sysctl_into(&mut mib, &mut info) == Some(KINFO_PROC_SIZE)
        && info
            .get(KINFO_PROC_P_STAT)
            .is_some_and(|&stat| u32::from(stat) == libc::SZOMB)
}

/// Every process id, or `None` when the kernel will not list them.
#[must_use]
#[inline]
pub fn all_pids() -> Option<Vec<i32>> {
    // SAFETY: a null buffer asks only for the current process count.
    let count = unsafe { libc::proc_listallpids(ptr::null_mut(), 0) };
    let slots = usize::try_from(count).ok().filter(|&slots| slots > 0)?;
    let mut pids: Vec<libc::c_int> = vec![0i32; slots.saturating_add(PID_SLACK)];
    let bytes = libc::c_int::try_from(size_of_val(pids.as_slice())).ok()?;
    // SAFETY: `pids` is writable for `bytes` bytes.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(
        usize::try_from(listed)
            .ok()
            .filter(|&entries| entries > 0)?,
    );
    Some(pids)
}

/// The `procargs` function.
#[must_use]
#[inline]
pub fn procargs(pid: i32) -> Option<Vec<u8>> {
    let mut argmax = [0u8; size_of::<libc::c_int>()];
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    let _argmax_len = sysctl_into(&mut mib, &mut argmax)?;
    let limit = usize::try_from(libc::c_int::from_ne_bytes(argmax)).ok()?;
    let mut buffer = vec![0u8; limit];
    let mut procargs_mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let len = sysctl_into(&mut procargs_mib, &mut buffer)?;
    buffer.truncate(len);
    Some(buffer)
}

fn sysctl_named<const N: usize>(name: &CStr) -> Option<[u8; N]> {
    let mut value = [0u8; N];
    let mut len = N;
    // SAFETY: `name` is NUL-terminated, `value` is writable for `len` bytes and no new value is set.
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            value.as_mut_ptr().cast(),
            &raw mut len,
            ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && len == N).then_some(value)
}

/// The `sysctl_i32` function.
#[must_use]
#[inline]
pub fn sysctl_i32(name: &CStr) -> Option<i32> {
    sysctl_named(name).map(i32::from_ne_bytes)
}

/// The `memsize` function.
#[must_use]
#[inline]
pub fn memsize() -> Option<u64> {
    sysctl_named(c"hw.memsize").map(u64::from_ne_bytes)
}

fn bsd_info(pid: libc::pid_t) -> Result<libc::proc_bsdinfo, Unread> {
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>())
        .ok()
        .ok_or(Unread::Unknown)?;
    errno::set(0);
    // SAFETY: `info` is writable for `size` bytes, the size of the `PROC_PIDTBSDINFO` record.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if written != size {
        return Err(if errno::get() == libc::ESRCH {
            Unread::Gone
        } else {
            Unread::Unknown
        });
    }
    // SAFETY: `proc_pidinfo` filled all `size` bytes, and every field is a plain integer or byte array.
    Ok(unsafe { info.assume_init() })
}

fn unread(pid: libc::pid_t, code: i32) -> Unread {
    match code {
        libc::ESRCH => Unread::Gone,
        libc::EPERM | libc::EACCES => bsd_info(pid).map_or_else(
            |error| {
                if error == Unread::Gone {
                    Unread::Gone
                } else {
                    Unread::Unknown
                }
            },
            |info| {
                if acts_for(info.pbi_uid, Some(info.pbi_ruid), effective_user_id()) {
                    Unread::Unknown
                } else {
                    Unread::Foreign {
                        gid: info.pbi_gid,
                        uid: info.pbi_uid,
                    }
                }
            },
        ),
        _ => Unread::Unknown,
    }
}

/// The `parent_and_name` function.
#[must_use]
#[inline]
pub fn parent_and_name(pid: libc::pid_t) -> Option<(u32, String)> {
    let record = bsd_info(pid).ok()?;
    let name: Vec<u8> = record
        .pbi_comm
        .iter()
        .take_while(|&&byte| byte != 0)
        .map(|&byte| byte.to_ne_bytes()[0])
        .collect();
    Some((record.pbi_ppid, String::from_utf8_lossy(&name).into_owned()))
}

fn vnode_path(raw: &[[libc::c_char; 32]; 32]) -> Option<PathBuf> {
    let bytes: Vec<u8> = raw
        .as_flattened()
        .iter()
        .map(|&byte| byte.to_ne_bytes()[0])
        .take_while(|&byte| byte != 0)
        .collect();
    (!bytes.is_empty()).then(|| PathBuf::from(OsString::from_vec(bytes)))
}

fn working_dir(pid: libc::pid_t) -> Result<Option<PathBuf>, Unread> {
    let mut info = MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
    let size = libc::c_int::try_from(size_of::<libc::proc_vnodepathinfo>())
        .ok()
        .ok_or(Unread::Unknown)?;
    errno::set(0);
    // SAFETY: `info` is writable for `size` bytes, the size of the `PROC_PIDVNODEPATHINFO` record.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if written != size {
        return Err(unread(pid, errno::get()));
    }
    // SAFETY: `proc_pidinfo` filled all `size` bytes, and every field is a plain integer or byte array.
    let record = unsafe { info.assume_init() };
    Ok(vnode_path(&record.pvi_cdir.vip_path))
}

fn open_fds(pid: libc::pid_t) -> Result<Vec<libc::proc_fdinfo>, Unread> {
    let entry = size_of::<libc::proc_fdinfo>();
    errno::set(0);
    // SAFETY: a null buffer asks only for the size of the descriptor list.
    let needed = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, ptr::null_mut(), 0) };
    let count = usize::try_from(needed)
        .ok()
        .filter(|&bytes| bytes > 0)
        .and_then(|bytes| bytes.checked_div(entry))
        .ok_or_else(|| unread(pid, errno::get()))?;
    let empty = libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    };
    let mut fds = vec![empty; count.saturating_add(FD_SLACK)];
    let capacity = libc::c_int::try_from(size_of_val(fds.as_slice()))
        .ok()
        .ok_or(Unread::Unknown)?;
    errno::set(0);
    // SAFETY: `fds` is writable for `capacity` bytes.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            capacity,
        )
    };
    let filled = usize::try_from(written)
        .ok()
        .filter(|&bytes| bytes > 0)
        .and_then(|bytes| bytes.checked_div(entry))
        .ok_or_else(|| unread(pid, errno::get()))?;
    fds.truncate(filled);
    Ok(fds)
}

fn fd_path(pid: libc::pid_t, fd: libc::c_int) -> Result<Option<PathBuf>, Unread> {
    let mut info = MaybeUninit::<VnodeFdInfoWithPath>::zeroed();
    let size = libc::c_int::try_from(size_of::<VnodeFdInfoWithPath>())
        .ok()
        .ok_or(Unread::Unknown)?;
    errno::set(0);
    // SAFETY: `info` is writable for `size` bytes, the size of the `PROC_PIDFDVNODEPATHINFO` record.
    let written = unsafe {
        libc::proc_pidfdinfo(
            pid,
            fd,
            PROC_PIDFDVNODEPATHINFO,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if written != size {
        return match errno::get() {
            libc::EBADF => Ok(None),
            code => Err(unread(pid, code)),
        };
    }
    // SAFETY: `proc_pidfdinfo` filled all `size` bytes, and every field is a plain integer or byte array.
    let record = unsafe { info.assume_init() };
    Ok(vnode_path(&record.pvip.vip_path))
}

/// The working directory and the open files of a process, or why the kernel did not report them.
///
/// # Errors
///
/// [`Unread`] when the process exited, belongs to another user, or could not be read.
#[inline]
pub fn open_paths(pid: libc::pid_t) -> Result<Vec<PathBuf>, Unread> {
    let vnode = u32::try_from(libc::PROX_FDTYPE_VNODE)
        .ok()
        .ok_or(Unread::Unknown)?;
    let mut paths: Vec<PathBuf> = working_dir(pid)?.into_iter().collect();
    for fd in open_fds(pid)? {
        if fd.proc_fdtype == vnode
            && let Some(path) = fd_path(pid, fd.proc_fd)?
        {
            paths.push(path);
        }
    }
    Ok(paths)
}
