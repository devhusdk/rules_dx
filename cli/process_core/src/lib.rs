#![forbid(unsafe_code)]

extern crate alloc;

pub mod bazel_prints;
pub mod capture;
pub mod groups;
pub mod heartbeat;
pub mod host;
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
pub mod state_loss;

use alloc::collections::BTreeMap;
use core::sync::atomic::{AtomicI32, Ordering};
use dx_path::host::Os;
use std::env;
use std::ffi::{OsStr, OsString};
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
    apply_env_changes(command, &bazel_env_changes());
}

#[inline]
#[must_use]
pub fn bazel_child_env() -> BTreeMap<String, String> {
    child_env(env::vars_os(), &bazel_env_changes())
}

fn bazel_env_changes() -> Vec<(&'static str, EnvChange)> {
    let mut changes: Vec<(&'static str, EnvChange)> =
        bazel_env_defaults(&|name| env::var_os(name), Os::host())
            .into_iter()
            .map(|(key, value)| (key, EnvChange::Set(OsString::from(value))))
            .collect();
    changes.extend(BAZEL_ENV.get().into_iter().flatten().cloned());
    changes
}

fn child_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    changes: &[(&'static str, EnvChange)],
) -> BTreeMap<String, String> {
    let mut seen: BTreeMap<String, String> = vars
        .into_iter()
        .map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        })
        .collect();
    for &(key, ref change) in changes {
        let present: Vec<String> = seen
            .keys()
            .filter(|name| same_var(name, key))
            .cloned()
            .collect();
        for name in present {
            drop(seen.remove(&name));
        }
        if let EnvChange::Set(ref value) = *change {
            drop(seen.insert(key.to_owned(), value.to_string_lossy().into_owned()));
        }
    }
    seen
}

fn same_var(name: &str, key: &str) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case(key)
    } else {
        name == key
    }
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

#[inline]
pub fn record_interrupt(signo: i32) {
    INTERRUPT.store(signo, Ordering::SeqCst);
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
