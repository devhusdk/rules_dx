//! The error type and exit codes shared by the dx crates.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "std::io::ErrorKind is non-exhaustive"
)]

/// Writes to the standard streams without panicking on a closed pipe.
pub mod stdio;

use core::error::Error;
use core::fmt;
use std::io;
use std::process::ExitCode;

/// Exit code of a run that succeeded.
pub const EXIT_SUCCESS: i32 = 0;
/// Exit code of a run that failed.
pub const EXIT_FAILURE: i32 = 1;
/// Exit code of a run that was invoked wrongly.
pub const EXIT_USAGE: i32 = 2;
/// Exit code of a run that hit an environment problem.
pub const EXIT_INFRA: i32 = 3;

/// The class of a dx failure, which picks the exit code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The work failed.
    Failure,
    /// The environment failed the work.
    Infra,
    /// The command line was wrong.
    Usage,
}

impl ErrorKind {
    /// The process exit code of this kind.
    #[inline]
    #[must_use]
    pub const fn exit_code(self) -> i32 {
        match self {
            Self::Usage => EXIT_USAGE,
            Self::Failure => EXIT_FAILURE,
            Self::Infra => EXIT_INFRA,
        }
    }
}

/// A dx failure: a kind and a message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DxError {
    kind: ErrorKind,
    message: String,
}

impl DxError {
    /// The process exit code of this error's kind.
    #[inline]
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        self.kind.exit_code()
    }

    /// An error of the failure kind.
    #[inline]
    pub fn failure<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self::new(ErrorKind::Failure, message)
    }

    /// An error whose kind follows the io error kind.
    #[inline]
    pub fn from_io<M>(message: M, error: &io::Error) -> Self
    where
        M: Into<String>,
    {
        match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => {
                Self::failure(message)
            }
            _ => Self::infra(message),
        }
    }

    /// An error of the infra kind.
    #[inline]
    pub fn infra<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self::new(ErrorKind::Infra, message)
    }

    /// The kind of this error.
    #[inline]
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The message of this error.
    #[inline]
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// An error of the given kind.
    #[inline]
    pub fn new<M>(kind: ErrorKind, message: M) -> Self
    where
        M: Into<String>,
    {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// An error of the usage kind.
    #[inline]
    pub fn usage<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self::new(ErrorKind::Usage, message)
    }

    /// This error with `context` put before its message.
    #[inline]
    #[must_use]
    pub fn with_context<C>(self, context: C) -> Self
    where
        C: fmt::Display,
    {
        Self {
            kind: self.kind,
            message: format!("{context}: {}", self.message),
        }
    }
}

impl fmt::Display for DxError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for DxError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        None
    }

    #[inline]
    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        None
    }
}

impl From<ErrorKind> for ExitCode {
    #[inline]
    fn from(kind: ErrorKind) -> Self {
        exit_code(kind.exit_code())
    }
}

impl From<DxError> for ExitCode {
    #[inline]
    fn from(error: DxError) -> Self {
        exit_code(error.exit_code())
    }
}

/// The process exit code for `code`, or 1 outside the byte range.
#[inline]
#[must_use]
pub fn exit_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_map_to_the_documented_codes() {
        assert_eq!(ErrorKind::Failure.exit_code(), 1i32);
        assert_eq!(ErrorKind::Usage.exit_code(), 2i32);
        assert_eq!(ErrorKind::Infra.exit_code(), 3i32);
    }

    #[test]
    fn constructors_set_kind_and_message() {
        let error = DxError::usage("bad flag");
        assert_eq!(error.kind(), ErrorKind::Usage);
        assert_eq!(error.message(), "bad flag");
        assert_eq!(error.to_string(), "bad flag");
        assert_eq!(error.exit_code(), EXIT_USAGE);
        assert_eq!(DxError::failure("x").exit_code(), EXIT_FAILURE);
        assert_eq!(DxError::infra("x").exit_code(), EXIT_INFRA);
    }

    #[test]
    fn with_context_prefixes_the_message_and_keeps_the_kind() {
        let error = DxError::infra("disk full").with_context("failed to write");
        assert_eq!(error.kind(), ErrorKind::Infra);
        assert_eq!(error.message(), "failed to write: disk full");
    }

    #[test]
    fn from_io_classifies_by_io_kind() {
        use std::io::{Error, ErrorKind as Io};
        for (kind, expected) in [
            (Io::NotFound, ErrorKind::Failure),
            (Io::InvalidInput, ErrorKind::Failure),
            (Io::InvalidData, ErrorKind::Failure),
            (Io::PermissionDenied, ErrorKind::Infra),
            (Io::IsADirectory, ErrorKind::Infra),
            (Io::Other, ErrorKind::Infra),
        ] {
            let error = DxError::from_io("m", &Error::from(kind));
            assert_eq!(error.kind(), expected, "{kind:?}");
            assert_eq!(error.message(), "m");
        }
    }

    #[test]
    fn exit_code_falls_back_to_failure_outside_u8() {
        assert_eq!(exit_code(0), ExitCode::from(0));
        assert_eq!(exit_code(2), ExitCode::from(2));
        assert_eq!(exit_code(3), ExitCode::from(3));
        assert_eq!(exit_code(300), ExitCode::from(1));
        assert_eq!(exit_code(-1), ExitCode::from(1));
        assert_eq!(ExitCode::from(ErrorKind::Usage), ExitCode::from(2));
    }

    #[test]
    fn converts_to_process_exit_code() {
        assert_eq!(ExitCode::from(DxError::usage("x")), ExitCode::from(2));
    }
}
