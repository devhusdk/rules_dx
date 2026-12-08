use dx_os_sys::win32;
use std::os::windows::io::AsHandle as _;

/// Graceful termination signal number.
pub(crate) const SIGTERM: i32 = 15;
/// Forced kill signal number.
pub(crate) const SIGKILL: i32 = 9;

/// Terminates `pid`; Windows has no graceful signal for a console-less server, so both kill.
pub(crate) fn send(pid: u32, _sig: i32) -> bool {
    win32::terminate(pid, 1).is_ok()
}

/// A process is alive while its handle is unsignaled; an exit code of 259 cannot fool this.
pub(crate) fn alive(pid: u32) -> bool {
    win32::open(pid, win32::Access::Wait)
        .and_then(|process| win32::is_running(process.as_handle()))
        .unwrap_or(false)
}

/// Suspends `pid`.
pub(crate) fn suspend(pid: u32) -> bool {
    win32::suspend(pid).is_ok()
}

/// Resumes `pid`.
pub(crate) fn resume(pid: u32) -> bool {
    win32::resume(pid).is_ok()
}
