#![expect(
    unsafe_code,
    reason = "sysctl, proc_listallpids and proc_pidinfo have no safe std or rustix API"
)]

use core::ffi::CStr;

const KINFO_PROC_SIZE: usize = 648;

const KINFO_PROC_P_STAT: usize = 36;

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
            core::ptr::null_mut(),
            0,
        )
    };
    (rc == 0).then_some(len)
}

/// The `start_timeval` function.
#[must_use]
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

/// The `all_pids` function.
#[must_use]
pub fn all_pids() -> Vec<i32> {
    // SAFETY: a null buffer asks only for the current process count.
    let count = unsafe { libc::proc_listallpids(core::ptr::null_mut(), 0) };
    let Ok(slots) = usize::try_from(count) else {
        return Vec::new();
    };
    let mut pids: Vec<libc::c_int> = vec![0; slots + 64];
    let Ok(bytes) = libc::c_int::try_from(core::mem::size_of_val(pids.as_slice())) else {
        return Vec::new();
    };
    // SAFETY: `pids` is writable for `bytes` bytes.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(listed).unwrap_or(0));
    pids
}

/// The `procargs` function.
#[must_use]
pub fn procargs(pid: i32) -> Option<Vec<u8>> {
    let mut argmax = [0u8; core::mem::size_of::<libc::c_int>()];
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    sysctl_into(&mut mib, &mut argmax)?;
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
            core::ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && len == N).then_some(value)
}

/// The `sysctl_i32` function.
#[must_use]
pub fn sysctl_i32(name: &CStr) -> Option<i32> {
    sysctl_named(name).map(i32::from_ne_bytes)
}

/// The `memsize` function.
#[must_use]
pub fn memsize() -> Option<u64> {
    sysctl_named(c"hw.memsize").map(u64::from_ne_bytes)
}

/// The `parent_and_name` function.
#[must_use]
pub fn parent_and_name(pid: libc::pid_t) -> Option<(u32, String)> {
    let mut info = core::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = libc::c_int::try_from(core::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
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
        return None;
    }
    // SAFETY: `proc_pidinfo` filled all `size` bytes, and every field is a plain integer or byte array.
    let record = unsafe { info.assume_init() };
    let name: Vec<u8> = record
        .pbi_comm
        .iter()
        .take_while(|&&byte| byte != 0)
        .map(|&byte| byte.to_ne_bytes()[0])
        .collect();
    Some((record.pbi_ppid, String::from_utf8_lossy(&name).into_owned()))
}
