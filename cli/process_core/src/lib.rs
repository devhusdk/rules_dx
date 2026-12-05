//! Run child processes and capture what they write.

#![forbid(unsafe_code)]
#![deny(
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::string_slice
)]

extern crate alloc;

/// Run a command and capture what it writes.
pub mod capture;
/// Process groups.
pub mod groups;
/// Child process lifecycle.
pub mod lifecycle;
/// Process listing.
#[cfg(unix)]
pub mod procs;
/// Process listing.
#[cfg(windows)]
#[path = "procs_windows.rs"]
pub mod procs;
#[cfg(test)]
#[path = "procs_tests.rs"]
mod procs_tests;
/// Shell quoting.
pub mod shell;

use core::sync::atomic::{AtomicI32, Ordering};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

/// The variable that marks a process started by dx.
pub const BAZEL_CHILD_ENV: &str = "DX_BAZEL_CHILD";

/// Changes dx decides at startup for every Bazel it starts, such as `BAZEL_SH`.
static BAZEL_ENV: OnceLock<Vec<(&'static str, EnvChange)>> = OnceLock::new();

static INTERRUPT: AtomicI32 = AtomicI32::new(0);

/// One change dx makes to the environment of each Bazel it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvChange {
    /// Remove the variable.
    Remove,
    /// Set the variable to this value.
    Set(OsString),
}

/// Gives `command` the Bazel environment when it runs the Bazel launcher.
///
/// That is `bazel_env_defaults` for this host plus the changes recorded by
/// `init_bazel_env`. Other programs are left alone, and a variable the caller
/// already set or removed on `command` keeps the caller's choice.
#[inline]
pub fn apply_bazel_env(command: &mut Command) {
    let mut changes: Vec<(&'static str, EnvChange)> =
        bazel_env_defaults(&|name| env::var_os(name), cfg!(target_os = "linux"))
            .into_iter()
            .map(|(key, value)| (key, EnvChange::Set(OsString::from(value))))
            .collect();
    changes.extend(BAZEL_ENV.get().into_iter().flatten().cloned());
    apply_env_changes(command, &changes);
}

fn apply_env_changes(command: &mut Command, changes: &[(&'static str, EnvChange)]) {
    if command.get_program() != OsStr::new(launcher_argv0()) {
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

/// The environment variables dx adds to each Bazel it starts on this host.
#[inline]
pub fn bazel_env_defaults(
    get: &dyn Fn(&str) -> Option<OsString>,
    linux: bool,
) -> Vec<(&'static str, &'static str)> {
    let tunables = get("GLIBC_TUNABLES")
        .is_some_and(|value| value.to_string_lossy().contains("glibc.malloc.arena_max"));
    let mut defaults = vec![(BAZEL_CHILD_ENV, "1")];
    if linux && get("MALLOC_ARENA_MAX").is_none() && !tunables {
        defaults.push(("MALLOC_ARENA_MAX", "2"));
    }
    defaults
}

/// Records the startup environment changes for every Bazel this process starts.
///
/// The first call wins; dx makes it once, after it parses the command line.
#[inline]
pub fn init_bazel_env(changes: Vec<(&'static str, EnvChange)>) {
    drop(BAZEL_ENV.set(changes));
}

/// The stop signal recorded so far, if any.
#[inline]
pub fn interrupted() -> Option<i32> {
    match INTERRUPT.load(Ordering::SeqCst) {
        0 => None,
        signo => Some(signo),
    }
}

/// The program name of the Bazel launcher.
#[inline]
#[must_use]
pub const fn launcher_argv0() -> &'static str {
    "bazel"
}

/// Gives the owner full access to `path` and everything under it, never following a symlink.
#[inline]
pub fn make_writable(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        permissions.set_mode(permissions.mode() | 0o700);
    }
    #[cfg(not(unix))]
    {
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "the directory must be writable to be removed"
        )]
        permissions.set_readonly(false);
    }
    if fs::set_permissions(path, permissions).is_err() && !metadata.is_dir() {
        return;
    }
    if metadata.is_dir() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            make_writable(&entry.path());
        }
    }
}

/// Records a stop signal; safe inside a signal handler.
#[inline]
pub fn record_interrupt(signo: i32) {
    INTERRUPT.store(signo, Ordering::SeqCst);
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
