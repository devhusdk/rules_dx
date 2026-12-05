/// Graceful termination signal number.
pub const SIGTERM: i32 = 15;
/// Forced kill signal number.
pub const SIGKILL: i32 = 9;

/// Signals are unsupported on this platform, so nothing is sent.
pub fn send(_pid: u32, _sig: i32) -> bool {
    false
}

/// Process liveness cannot be probed on this platform.
pub fn alive(_pid: u32) -> bool {
    false
}

/// Suspending a process is unsupported on this platform.
pub fn suspend(_pid: u32) -> bool {
    false
}

/// Resuming a process is unsupported on this platform.
pub fn resume(_pid: u32) -> bool {
    false
}
