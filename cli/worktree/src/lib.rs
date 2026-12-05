//! The crate.

#[cfg(test)]
extern crate alloc;

/// The `bazel` module.
pub mod bazel;
mod cache;
/// The `disk` module.
pub mod disk;
mod git;
/// The `hook` module.
pub mod hook;
#[cfg(test)]
mod hooks_tests;
/// The `host` module.
pub mod host;
mod keep;
/// The `ops` module.
pub mod ops;
/// The `pool` module.
pub mod pool;
/// The `reap` module.
pub mod reap;
#[cfg(test)]
mod reaping_tests;
/// The `setup` module.
pub mod setup;
#[cfg(test)]
mod tests;

use core::fmt::{self, Display, Formatter};
use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::Path;

/// The `WorktreeError` struct.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
    pub const fn exit(&self) -> i32 {
        match self.signal {
            Some(signo) => dx_process::interrupted_code(signo),
            None if self.usage => dx_process::pre_exec_code(),
            None => dx_process::operational_code(),
        }
    }

    pub(crate) fn git<S>(args: &[S], stderr: &str) -> Self
    where
        S: AsRef<OsStr>,
    {
        let command = args
            .first()
            .map_or_else(|| "git".into(), |arg| arg.as_ref().to_string_lossy());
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
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// The `reclaim_for_build` function.
#[must_use]
#[inline]
pub fn reclaim_for_build(workspace: &Path) -> Option<String> {
    let env = |name: &str| env::var(name).ok();
    let cache_base = pool::cache_base(&env).ok()?;
    reclaim_for_build_with(workspace, &cache_base, &host::SYSTEM)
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
        Ok(Some(done)) if done.removed || done.skipped => Some(done.warning.message),
        Ok(_) => None,
        Err(error) => Some(ops::reclaim_failed(&error).message),
    }
}
