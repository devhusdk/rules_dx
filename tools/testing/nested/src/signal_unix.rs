pub(crate) const SIGTERM: i32 = 15;
pub(crate) const SIGKILL: i32 = 9;

#[cfg(target_os = "linux")]
const STOP: i32 = 19;
#[cfg(target_os = "linux")]
const CONT: i32 = 18;
#[cfg(not(target_os = "linux"))]
const STOP: i32 = 17;
#[cfg(not(target_os = "linux"))]
const CONT: i32 = 19;

pub(crate) fn send(pid: u32, sig: i32) -> bool {
    let Ok(target) = i32::try_from(pid) else {
        return false;
    };
    // SAFETY: kill only reads its integer arguments.
    unsafe { kill(target, sig) == 0 }
}

pub(crate) fn alive(pid: u32) -> bool {
    send(pid, 0)
}

pub(crate) fn suspend(pid: u32) -> bool {
    send(pid, STOP)
}

pub(crate) fn resume(pid: u32) -> bool {
    send(pid, CONT)
}

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}
