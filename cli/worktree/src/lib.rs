//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// The `bazel` module.
pub mod bazel;
mod cache;
/// The `disk` module.
pub mod disk;
mod git;
/// The `hook` module.
pub mod hook;
/// The `host` module.
pub mod host;
/// The `ops` module.
pub mod ops;
/// The `pool` module.
pub mod pool;
/// The `reap` module.
pub mod reap;
/// The `setup` module.
pub mod setup;
#[cfg(test)]
mod tests;

use core::fmt::Display;
use core::fmt::Formatter;
use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::Path;

pub use hook::HookKind;
pub use pool::{Record, Who, hold_busy, lease_for_dir, lease_for_workspace};

/// The `reclaim_for_build` function.
#[must_use]
#[inline]
pub fn reclaim_for_build(workspace: &Path) -> Option<String> {
    let env = |name: &str| env::var(name).ok();
    let cache_base = pool::cache_base(&env).ok()?;
    reclaim_for_build_with(workspace, &cache_base, &host::SystemHost)
}

fn reclaim_for_build_with(
    workspace: &Path,
    cache_base: &Path,
    host: &dyn host::Host,
) -> Option<String> {
    let low = ops::low_disk(host, cache_base)?;
    let Some(pool) = pool::Pool::find(workspace, cache_base) else {
        let reclaimed = ops::reclaim_unpooled(host, low);
        return (reclaimed.removed || reclaimed.skipped).then_some(reclaimed.warning.message);
    };
    match ops::reclaim_if_low(&pool, host, pool.slot_of(workspace)) {
        Ok(reclaimed) => reclaimed
            .filter(|reclaimed| reclaimed.removed || reclaimed.skipped)
            .map(|reclaimed| reclaimed.warning.message),
        Err(error) => Some(ops::reclaim_failed(&error).message),
    }
}

/// The `WorktreeError` struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeError {
    /// The `code` field.
    pub code: &'static str,
    /// The `message` field.
    pub message: String,
    /// The `signal` field.
    pub signal: Option<i32>,
    /// The `usage` field.
    pub usage: bool,
}

impl WorktreeError {
    /// The `exit` function.
    #[must_use]
    #[inline]
    pub fn exit(&self) -> i32 {
        if let Some(signo) = self.signal {
            dx_process::interrupted_code(signo)
        } else if self.usage {
            dx_process::pre_exec_code()
        } else {
            dx_process::operational_code()
        }
    }

    pub(crate) fn git<S>(args: &[S], stderr: &str) -> Self
    where
        S: AsRef<OsStr>,
    {
        let command = args
            .first()
            .map_or("git".into(), |arg| arg.as_ref().to_string_lossy());
        Self::refused("git_failed", &format!("git {command} failed: {stderr}"))
    }

    pub(crate) fn refused(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
            signal: None,
            usage: false,
        }
    }

    /// The `stopped` function.
    #[must_use]
    #[inline]
    pub fn stopped(signo: i32) -> Self {
        Self {
            code: "cancelled",
            message: format!("stopped by signal {signo}"),
            signal: Some(signo),
            usage: false,
        }
    }

    /// The `usage` function.
    #[must_use]
    #[inline]
    pub fn usage(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
            signal: None,
            usage: true,
        }
    }
}

impl From<io::Error> for WorktreeError {
    #[inline]
    fn from(error: io::Error) -> Self {
        Self::refused("io_failed", &error.to_string())
    }
}

impl Display for WorktreeError {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.message)
    }
}
