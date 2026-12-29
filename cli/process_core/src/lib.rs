#![forbid(unsafe_code)]

extern crate alloc;

pub mod bazel_errors;
pub mod bazel_prints;
pub mod capture;
pub mod groups;
pub mod heartbeat;
pub mod host;
pub mod lifecycle;
pub mod owned_dir;
#[cfg(unix)]
pub mod procs;
#[cfg(windows)]
#[path = "procs_windows.rs"]
pub mod procs;
#[cfg(test)]
#[path = "procs_tests.rs"]
mod procs_tests;
pub mod shell;
pub mod state_loss;

#[cfg(unix)]
use core::sync::atomic::fence;
use core::sync::atomic::{AtomicI32, Ordering};
#[cfg(unix)]
use dx_os_sys::fd;
use std::ffi::{OsStr, OsString};
use std::io;
#[cfg(unix)]
use std::os::fd::{AsFd, OwnedFd};
use std::process::Command;
use std::sync::OnceLock;

pub const BAZEL_CHILD_ENV: &str = "DX_BAZEL_CHILD";

pub const CA_BUNDLE_ENV: &str = "SSL_CERT_FILE";

pub const NETWORK_ENV: [&str; 8] = [
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    CA_BUNDLE_ENV,
    "SSL_CERT_DIR",
];

pub const DOWNLOADER_CONFIG_ENV: &str = "DX_DOWNLOADER_CONFIG";

pub const CREDENTIAL_HELPERS_ENV: &str = "DX_CREDENTIAL_HELPERS";

pub const WORKTREE_HOLDER_ENV: &str = "DX_WORKTREE_HOLDER";

pub const WORKTREE_SESSION_ENV: &str = "DX_WORKTREE_SESSION";

// Why: Windows opens a process ID that nobody has with this error. Every other error says nothing about the process.
const ERROR_INVALID_PARAMETER: i32 = 87;

static BAZEL_ENV: OnceLock<Vec<(&'static str, OsString)>> = OnceLock::new();

#[cfg(unix)]
static WAKE: OnceLock<(OwnedFd, OwnedFd)> = OnceLock::new();

static INTERRUPT: AtomicI32 = AtomicI32::new(0);

#[inline]
#[must_use]
pub fn alive_on_windows(opened: io::Result<io::Result<bool>>) -> bool {
    match opened {
        Ok(running) => running.unwrap_or(true),
        Err(error) => error.raw_os_error() != Some(ERROR_INVALID_PARAMETER),
    }
}

#[inline]
pub fn apply_bazel_env(command: &mut Command) {
    let mut vars = vec![(BAZEL_CHILD_ENV, OsString::from("1"))];
    vars.extend(BAZEL_ENV.get().into_iter().flatten().cloned());
    apply_env(command, &vars);
}

fn apply_env(command: &mut Command, vars: &[(&'static str, OsString)]) {
    if !state_loss::is_bazel(command.get_program()) {
        return;
    }
    for &(key, ref value) in vars {
        if command.get_envs().any(|(name, _)| name == OsStr::new(key)) {
            continue;
        }
        let _: &mut Command = command.env(key, value);
    }
}

#[inline]
pub fn init_bazel_env(vars: Vec<(&'static str, OsString)>) {
    drop(BAZEL_ENV.set(vars));
}

#[inline]
pub fn interrupted() -> Option<i32> {
    match INTERRUPT.load(Ordering::SeqCst) {
        0 => None,
        signo => Some(signo),
    }
}

#[inline]
#[must_use]
pub const fn launcher_argv0() -> &'static str {
    "bazel"
}

#[must_use]
#[inline]
pub fn with_program(program: &str, mut argv: Vec<String>) -> Vec<String> {
    if let Some(first) = argv.first_mut() {
        program.clone_into(first);
    }
    argv
}

#[inline]
pub fn record_interrupt(signo: i32) {
    INTERRUPT.store(signo, Ordering::SeqCst);
    #[cfg(unix)]
    {
        fence(Ordering::SeqCst);
        if let Some(wake) = WAKE.get() {
            let _full = fd::write_byte(&wake.1);
        }
    }
}

// Why: a signal that lands after the check and before the wait must still end the wait, so the handler leaves a byte that nobody reads.
#[cfg(unix)]
#[inline]
pub fn wait_for_input<Input>(input: Input) -> io::Result<()>
where
    Input: AsFd,
{
    let wake = if let Some(wake) = WAKE.get() {
        wake
    } else {
        let pipe = fd::pipe_nonblocking()?;
        WAKE.get_or_init(|| pipe)
    };
    // Why: with the fence in record_interrupt, a stop on another thread sees the pipe or is seen here.
    fence(Ordering::SeqCst);
    while interrupted().is_none() {
        match fd::wait_either(&input, &wake.0) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            ended => return ended,
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
