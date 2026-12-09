#![forbid(unsafe_code)]

extern crate alloc;

pub mod capture;
pub mod groups;
pub mod lifecycle;
#[cfg(unix)]
pub mod procs;
#[cfg(windows)]
#[path = "procs_windows.rs"]
pub mod procs;
#[cfg(test)]
#[path = "procs_tests.rs"]
mod procs_tests;
pub mod shell;

use core::sync::atomic::{AtomicI32, Ordering};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

pub const BAZEL_CHILD_ENV: &str = "DX_BAZEL_CHILD";

static BAZEL_ENV: OnceLock<Vec<(&'static str, EnvChange)>> = OnceLock::new();

static INTERRUPT: AtomicI32 = AtomicI32::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvChange {
    Remove,
    Set(OsString),
}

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

#[inline]
pub fn record_interrupt(signo: i32) {
    INTERRUPT.store(signo, Ordering::SeqCst);
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
