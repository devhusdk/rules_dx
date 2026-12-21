use dx_os_sys::process::{SIGCONT, SIGSTOP};
pub(crate) use dx_os_sys::process::{SIGKILL, SIGQUIT, SIGTERM};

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
    send(pid, SIGSTOP)
}

pub(crate) fn resume(pid: u32) -> bool {
    send(pid, SIGCONT)
}

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}
