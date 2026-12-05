#![cfg_attr(
    windows,
    expect(unsafe_code, reason = "console control has no safe std API")
)]

#[cfg(windows)]
use std::io;
#[cfg(windows)]
use windows_sys::Win32::System::Console::{
    AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent, GetConsoleProcessList,
    SetConsoleCtrlHandler,
};
#[cfg(windows)]
use windows_sys::core::BOOL;

#[cfg(windows)]
const LIST_ATTEMPTS: usize = 8;

/// The `CtrlEvent` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CtrlEvent {
    /// The `Break` variant.
    Break,
    /// The `Close` variant.
    Close,
    /// The `Interrupt` variant.
    Interrupt,
    /// The `Logoff` variant.
    Logoff,
    /// The `Shutdown` variant.
    Shutdown,
}

impl CtrlEvent {
    /// The `from_raw` function.
    #[must_use]
    #[inline]
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Interrupt),
            1 => Some(Self::Break),
            2 => Some(Self::Close),
            5 => Some(Self::Logoff),
            6 => Some(Self::Shutdown),
            _ => None,
        }
    }
}

/// A console control handler that `add_handler` installs.
#[cfg(windows)]
pub trait CtrlHandler {
    /// Handles a console control event and reports whether it was consumed.
    fn handle(event: CtrlEvent) -> bool;
}

#[cfg(windows)]
struct SwallowCtrlC;

#[cfg(windows)]
impl CtrlHandler for SwallowCtrlC {
    fn handle(event: CtrlEvent) -> bool {
        event == CtrlEvent::Interrupt
    }
}

#[cfg(windows)]
pub(crate) extern "system" fn trampoline<H>(raw: u32) -> BOOL
where
    H: CtrlHandler,
{
    CtrlEvent::from_raw(raw).map_or(0i32, |event| BOOL::from(H::handle(event)))
}

/// Adds `H` to the console control handlers of this process.
///
/// # Errors
/// Returns an error when the handler cannot be added.
#[cfg(windows)]
#[inline]
pub fn add_handler<H>() -> io::Result<()>
where
    H: CtrlHandler,
{
    // SAFETY: the trampoline is a static function that lives as long as the process.
    let added = unsafe { SetConsoleCtrlHandler(Some(trampoline::<H>), 1i32) };
    if added == 0i32 {
        return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
    }
    Ok(())
}

/// Clears the inherited flag that makes this process ignore Ctrl-C.
///
/// # Errors
/// Returns an error when the flag cannot be cleared.
#[cfg(windows)]
#[inline]
pub fn restore_ctrl_c() -> io::Result<()> {
    // SAFETY: a null handler with add = 0 only clears the inherited ignore flag.
    let restored = unsafe { SetConsoleCtrlHandler(None, 0i32) };
    if restored == 0i32 {
        return Err(io::Error::last_os_error()); // LCOV_EXCL_LINE - reason: Win32 call fails only when the OS is out of resources, issue: 8104
    }
    Ok(())
}

/// Makes this process swallow Ctrl-C.
///
/// # Errors
/// Returns an error when the handler cannot be added.
#[cfg(windows)]
#[inline]
pub fn ignore_ctrl_c() -> io::Result<()> {
    add_handler::<SwallowCtrlC>()
}

/// Sends Ctrl-C to the console of process `pid`.
///
/// # Errors
/// Returns an error when the console cannot be attached or the event cannot be sent.
#[cfg(windows)]
#[inline]
pub fn send_ctrl_c(pid: u32) -> io::Result<()> {
    // SAFETY: FreeConsole takes no arguments; it fails only when there is no console to leave.
    let _unused1 = unsafe { FreeConsole() };
    // SAFETY: AttachConsole takes a plain process id.
    if unsafe { AttachConsole(pid) } == 0i32 {
        let error = io::Error::last_os_error();
        return Err(io::Error::new(
            error.kind(),
            format!("cannot attach to the console of process {pid}: {error}"),
        ));
    }
    // SAFETY: a null handler with add = 1 only sets this process's ignore-Ctrl-C flag.
    if unsafe { SetConsoleCtrlHandler(None, 1i32) } == 0i32 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GenerateConsoleCtrlEvent takes plain integers; group 0 is the whole console.
    if unsafe { GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) } == 0i32 {
        let error = io::Error::last_os_error();
        return Err(io::Error::new(
            error.kind(),
            format!("cannot send Ctrl-C to the console of process {pid}: {error}"),
        ));
    }
    Ok(())
}

/// The ids of the processes attached to this console.
#[cfg(windows)]
#[must_use]
#[inline]
pub fn process_ids() -> Vec<u32> {
    let mut list = vec![0u32; 64];
    for _ in 0..LIST_ATTEMPTS {
        let capacity = u32::try_from(list.len()).unwrap_or(u32::MAX);
        // SAFETY: list is valid for `capacity` u32 entries.
        let returned = unsafe { GetConsoleProcessList(list.as_mut_ptr(), capacity) };
        let count = usize::try_from(returned).unwrap_or(0);
        if count <= list.len() {
            list.truncate(count);
            return list;
            // LCOV_EXCL_START - reason: the list outgrowing its buffer between two calls, issue: 8104
        }
        list.resize(count.saturating_add(16), 0);
    }
    Vec::new()
    // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
}
