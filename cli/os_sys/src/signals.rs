#![expect(unsafe_code, reason = "signal masks have no safe std or rustix API")]

use alloc::ffi::CString;
use core::ffi::c_char;
use core::fmt;
use core::mem;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

static UNLINK_ON_STOP: AtomicPtr<c_char> = AtomicPtr::new(ptr::null_mut());

pub(crate) type InfoHandler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);

/// The `Blocked` struct.
pub struct Blocked {
    previous: libc::sigset_t,
}

impl fmt::Debug for Blocked {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Blocked").finish_non_exhaustive()
    }
}

impl Blocked {
    /// The `new` function.
    #[must_use = "the signals are unblocked again when the guard drops"]
    #[inline]
    pub fn new(signals: &[i32]) -> Self {
        let set = set_of(signals);
        let mut previous = empty_set();
        // SAFETY: set and previous are valid, initialized sigset_t values.
        let _unused1 =
            unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &raw const set, &raw mut previous) };
        Self { previous }
    }
}

impl Drop for Blocked {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: previous was saved by pthread_sigmask; a null old-set pointer is permitted.
        let _unused2 = unsafe {
            libc::pthread_sigmask(libc::SIG_SETMASK, &raw const self.previous, ptr::null_mut())
        };
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Handler {
    Info(InfoHandler),
    Plain(extern "C" fn(libc::c_int)),
}

/// The `allow_background_tty_writes` function.
#[inline]
pub fn allow_background_tty_writes() {
    let set = set_of(&[libc::SIGTTOU]);
    // SAFETY: set is a valid, initialized sigset_t and a null old-set pointer is permitted.
    let _unused3 =
        unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &raw const set, ptr::null_mut()) };
}

/// The `blocked` function.
#[must_use]
#[inline]
pub fn blocked(signo: i32) -> bool {
    let mut current = empty_set();
    // SAFETY: current is a valid sigset_t out-pointer and a null new set only reads the mask.
    let _unused4 = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, ptr::null(), &raw mut current) };
    member(current, signo)
}

/// The `pending` function.
#[inline]
pub fn pending(signals: &[i32]) -> impl Iterator<Item = i32> {
    let mut set = empty_set();
    // SAFETY: set is a valid sigset_t out-pointer.
    let _unused5 = unsafe { libc::sigpending(&raw mut set) };
    signals
        .iter()
        .copied()
        .filter(move |&signo| member(set, signo))
}

// LCOV_EXCL_START - reason: replaces the test process's own stop handlers, issue: 8104
/// # Safety
///
/// `handler` must only call async-signal-safe functions.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub unsafe fn handle_stops(handler: extern "C" fn(i32)) -> io::Result<()> {
    // SAFETY: sigaction is plain C data for which all-zero is valid.
    let mut action: libc::sigaction = unsafe { mem::zeroed() };
    set_handler(&mut action, Handler::Plain(handler));
    action.sa_flags = libc::SA_RESTART;
    action.sa_mask = empty_set();
    for signo in crate::STOP_SIGNALS {
        // SAFETY: sigaction is plain C data for which all-zero is valid.
        let mut inherited: libc::sigaction = unsafe { mem::zeroed() };
        // SAFETY: action and inherited are valid sigaction values; the caller vouches for the handler.
        check(unsafe { libc::sigaction(signo, &raw const action, &raw mut inherited) })?;
        if signo == libc::SIGHUP && inherited.sa_sigaction == libc::SIG_IGN {
            // SAFETY: inherited was filled by sigaction and a null old-action pointer is permitted.
            check(unsafe { libc::sigaction(signo, &raw const inherited, ptr::null_mut()) })?;
        }
    }
    Ok(())
}
// LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104

/// The `raise_default` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn raise_default(signo: i32) -> io::Result<()> {
    // SAFETY: SIG_DFL installs no handler code.
    if unsafe { libc::signal(signo, libc::SIG_DFL) } == libc::SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: raise takes a plain signal number.
    check(unsafe { libc::raise(signo) })
}

/// The `ignore` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn ignore(signo: i32) -> io::Result<()> {
    // SAFETY: SIG_IGN installs no handler code.
    if unsafe { libc::signal(signo, libc::SIG_IGN) } == libc::SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

extern "C" fn unlink_and_exit(signo: i32) {
    let path = UNLINK_ON_STOP.load(Ordering::SeqCst);
    if !path.is_null() {
        // SAFETY: path is a leaked NUL-terminated CString and unlink is async-signal-safe.
        let _unused6 = unsafe { libc::unlink(path) };
    }
    // SAFETY: _exit is async-signal-safe.
    unsafe { libc::_exit(128i32.saturating_add(signo)) }
}

/// The `unlink_on_stop` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn unlink_on_stop(path: &Path) -> io::Result<()> {
    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} contains a NUL byte at offset {}",
                path.display(),
                error.nul_position()
            ),
        )
    })?;
    UNLINK_ON_STOP.store(c_path.into_raw(), Ordering::SeqCst);
    // SAFETY: sigaction is plain C data for which all-zero is valid.
    let mut action: libc::sigaction = unsafe { mem::zeroed() };
    set_handler(&mut action, Handler::Plain(unlink_and_exit));
    action.sa_mask = empty_set();
    for signo in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: action is a valid sigaction whose handler calls only unlink and _exit.
        check(unsafe { libc::sigaction(signo, &raw const action, ptr::null_mut()) })?;
    }
    Ok(())
}

/// The `hold_stop` function.
#[must_use = "the stop signals are released again when the guard drops"]
#[inline]
pub fn hold_stop() -> Blocked {
    Blocked::new(&[libc::SIGINT, libc::SIGTERM])
}

/// The `keep_on_stop` function.
#[inline]
pub fn keep_on_stop() {
    UNLINK_ON_STOP.store(ptr::null_mut(), Ordering::SeqCst);
}

pub(crate) fn set_handler(action: &mut libc::sigaction, handler: Handler) {
    const {
        assert!(
            size_of::<InfoHandler>() == size_of::<libc::sighandler_t>(),
            "a function pointer must fit sa_sigaction"
        );
        assert!(
            align_of::<InfoHandler>() == align_of::<libc::sighandler_t>(),
            "a function pointer must share the alignment of sa_sigaction"
        );
    }
    let slot = &raw mut action.sa_sigaction;
    match handler {
        // SAFETY: sa_sigaction is a sighandler_t holding the handler address, and the const block above pins function pointers to its size and alignment.
        Handler::Plain(plain) => unsafe { slot.cast::<extern "C" fn(libc::c_int)>().write(plain) },
        // SAFETY: as above; the caller sets SA_SIGINFO so the kernel calls it with three arguments.
        Handler::Info(info) => unsafe { slot.cast::<InfoHandler>().write(info) },
    }
}

fn check(status: libc::c_int) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(crate) fn empty_set() -> libc::sigset_t {
    // SAFETY: sigset_t is plain C data for which all-zero is valid.
    let mut set: libc::sigset_t = unsafe { mem::zeroed() };
    // SAFETY: set is a valid sigset_t.
    let _unused7 = unsafe { libc::sigemptyset(&raw mut set) };
    set
}

pub(crate) fn set_of(signals: &[i32]) -> libc::sigset_t {
    let mut set = empty_set();
    for &signo in signals {
        // SAFETY: set is a valid, initialized sigset_t.
        let _unused8 = unsafe { libc::sigaddset(&raw mut set, signo) };
    }
    set
}

fn member(set: libc::sigset_t, signo: i32) -> bool {
    // SAFETY: set is a valid, initialized sigset_t.
    unsafe { libc::sigismember(&raw const set, signo) == 1i32 }
}

#[cfg(test)]
#[path = "signals_tests.rs"]
mod signals_tests;
