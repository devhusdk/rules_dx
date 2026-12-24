#![forbid(unsafe_code)]

extern crate alloc;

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
use dx_path::host::Os;
use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
#[cfg(unix)]
use std::os::fd::{AsFd, OwnedFd};
use std::process::Command;
use std::sync::OnceLock;

pub const BAZEL_CHILD_ENV: &str = "DX_BAZEL_CHILD";

pub const CA_BUNDLE_ENV: &str = "SSL_CERT_FILE";

pub const DOWNLOADER_CONFIG_ENV: &str = "DX_DOWNLOADER_CONFIG";

pub const WORKTREE_HOLDER_ENV: &str = "DX_WORKTREE_HOLDER";

pub const WORKTREE_SESSION_ENV: &str = "DX_WORKTREE_SESSION";

// Why: Windows opens a process ID that nobody has with this error. Every other error says nothing about the process.
const ERROR_INVALID_PARAMETER: i32 = 87;

static BAZEL_ENV: OnceLock<Vec<(&'static str, EnvChange)>> = OnceLock::new();

#[cfg(unix)]
static WAKE: OnceLock<(OwnedFd, OwnedFd)> = OnceLock::new();

static INTERRUPT: AtomicI32 = AtomicI32::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvChange {
    Remove,
    Set(OsString),
}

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
    let mut changes: Vec<(&'static str, EnvChange)> =
        bazel_env_defaults(&|name| env::var_os(name), Os::host())
            .into_iter()
            .map(|(key, value)| (key, EnvChange::Set(OsString::from(value))))
            .collect();
    changes.extend(BAZEL_ENV.get().into_iter().flatten().cloned());
    apply_env_changes(command, &changes);
}

fn apply_env_changes(command: &mut Command, changes: &[(&'static str, EnvChange)]) {
    if !state_loss::is_bazel(command.get_program()) {
        return;
    }
    for &(key, ref change) in changes {
        if command.get_envs().any(|(name, _)| name == OsStr::new(key)) {
            continue;
        }
        match *change {
            EnvChange::Set(ref value) => {
                let _: &mut Command = command.env(key, value);
            }
            EnvChange::Remove => {
                let _: &mut Command = command.env_remove(key);
            }
        }
    }
}

#[inline]
pub fn bazel_env_defaults(
    get: &dyn Fn(&str) -> Option<OsString>,
    os: Os,
) -> Vec<(&'static str, &'static str)> {
    let tunables = get("GLIBC_TUNABLES")
        .is_some_and(|value| value.to_string_lossy().contains("glibc.malloc.arena_max"));
    let mut defaults = vec![(BAZEL_CHILD_ENV, "1")];
    if os == Os::Linux && get("MALLOC_ARENA_MAX").is_none() && !tunables {
        defaults.push(("MALLOC_ARENA_MAX", "2"));
    }
    defaults
}

#[inline]
pub fn init_bazel_env(changes: Vec<(&'static str, EnvChange)>) {
    drop(BAZEL_ENV.set(changes));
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
