#[cfg(test)]
extern crate alloc;

pub mod bazel;
pub mod bazelisk;
mod cache;
mod configs;
#[cfg(test)]
mod configs_tests;
pub mod disk;
mod fingerprint;
mod git;
pub mod hook;
#[cfg(test)]
mod hooks_tests;
pub mod host;
mod index;
#[cfg(test)]
mod index_tests;
mod keep;
pub mod ops;
pub mod pool;
pub mod reap;
#[cfg(test)]
mod reaping_tests;
#[cfg(test)]
mod scratch_tests;
pub mod setup;
#[cfg(test)]
mod tests;
mod written;

use core::fmt::{self, Display, Formatter};
use dx_atomic_fs::path_io::PathIoError;
use dx_error::code::ErrorCode;
use std::ffi::OsStr;
use std::io;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WorktreeError {
    pub code: ErrorCode,
    pub message: String,
    pub signal: Option<i32>,
    pub usage: bool,
}

impl WorktreeError {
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
        Self::refused(
            ErrorCode::GitFailed,
            &format!("git {command} failed: {stderr}"),
        )
    }

    pub(crate) fn git_failed<S>(args: &[S], error: &dx_process_core::capture::GitError) -> Self
    where
        S: AsRef<OsStr>,
    {
        Self::git(args, &error.stderr_text())
    }

    pub(crate) fn refused(code: ErrorCode, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
            signal: None,
            usage: false,
        }
    }

    #[must_use]
    #[inline]
    pub fn stopped(signo: i32) -> Self {
        Self {
            code: ErrorCode::Cancelled,
            message: format!("stopped by signal {signo}"),
            signal: Some(signo),
            usage: false,
        }
    }

    #[must_use]
    #[inline]
    pub fn usage(code: ErrorCode, message: &str) -> Self {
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
        Self::refused(ErrorCode::IoFailed, &error.to_string())
    }
}

impl From<PathIoError> for WorktreeError {
    #[inline]
    fn from(error: PathIoError) -> Self {
        Self::refused(ErrorCode::IoFailed, &error.to_string())
    }
}

impl Display for WorktreeError {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
