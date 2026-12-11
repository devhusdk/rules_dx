use core::ptr;

pub const KINFO_PROC_SIZE: usize = 648;

pub fn sysctl_into(mib: &mut [libc::c_int], buffer: &mut [u8]) -> Option<usize> {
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
