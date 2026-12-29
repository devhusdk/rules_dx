pub mod code;
mod location;
pub mod notice;
pub mod stdio;
pub mod tool;
pub mod verdict;

use core::error::Error;
use core::fmt;
use std::io;
use std::process::ExitCode;

pub use location::{Location, line_at};

#[macro_export]
macro_rules! docs_url {
    ($page:literal) => {
        concat!("https://devhusdk.github.io/rules_dx/docs/", $page, ".html")
    };
}

pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_INFRA: i32 = 36;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    Failure,
    Infra,
    Usage,
}

impl ErrorKind {
    #[inline]
    #[must_use]
    pub const fn exit_code(self) -> i32 {
        match self {
            Self::Usage => EXIT_USAGE,
            Self::Failure => EXIT_FAILURE,
            Self::Infra => EXIT_INFRA,
        }
    }

    #[inline]
    #[must_use]
    pub fn of_io(error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => {
                Self::Failure
            }
            _ => Self::Infra,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DxError {
    kind: ErrorKind,
    location: Option<Location>,
    message: String,
}

impl DxError {
    #[inline]
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        self.kind.exit_code()
    }

    #[inline]
    pub fn failure<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self::new(ErrorKind::Failure, message)
    }

    #[inline]
    pub fn from_io<M>(message: M, error: &io::Error) -> Self
    where
        M: Into<String>,
    {
        Self::new(ErrorKind::of_io(error), message)
    }

    #[inline]
    pub fn infra<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self::new(ErrorKind::Infra, message)
    }

    #[inline]
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    #[inline]
    #[must_use]
    pub const fn location(&self) -> Option<&Location> {
        self.location.as_ref()
    }

    #[inline]
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[inline]
    pub fn new<M>(kind: ErrorKind, message: M) -> Self
    where
        M: Into<String>,
    {
        Self {
            kind,
            location: None,
            message: message.into(),
        }
    }

    #[inline]
    #[must_use]
    pub fn reworded<M>(&self, message: M) -> Self
    where
        M: Into<String>,
    {
        Self::new(self.kind, message).with_location(self.location.clone())
    }

    #[inline]
    pub fn usage<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self::new(ErrorKind::Usage, message)
    }

    #[inline]
    #[must_use]
    pub fn with_context<C>(self, context: C) -> Self
    where
        C: fmt::Display,
    {
        Self {
            message: format!("{context}: {}", self.message),
            ..self
        }
    }

    #[inline]
    #[must_use]
    pub fn with_location(self, location: Option<Location>) -> Self {
        Self { location, ..self }
    }
}

impl fmt::Display for DxError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for DxError {}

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

#[inline]
#[must_use]
pub fn exit_code(code: i32) -> ExitCode {
    ExitCode::from(exit_byte(Some(code)))
}

#[inline]
#[must_use]
pub fn exit_byte(code: Option<i32>) -> u8 {
    code.and_then(|code| u8::try_from(code).ok()).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_map_to_the_documented_codes() {
        assert_eq!(ErrorKind::Failure.exit_code(), 1i32);
        assert_eq!(ErrorKind::Usage.exit_code(), 2i32);
        assert_eq!(ErrorKind::Infra.exit_code(), 36i32);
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
    fn with_context_prefixes_the_message_and_keeps_the_rest() {
        let place = Location::new("security.toml").with_line(Some(3));
        let error = DxError::infra("disk full")
            .with_location(Some(place.clone()))
            .with_context("failed to write");
        assert_eq!(error.kind(), ErrorKind::Infra);
        assert_eq!(error.location(), Some(&place));
        assert_eq!(error.message(), "failed to write: disk full");
    }

    #[test]
    fn reworded_changes_only_the_message() {
        let place = Location::new("security.toml").with_line(Some(3));
        let error = DxError::infra("disk full").with_location(Some(place.clone()));
        assert_eq!(
            error.reworded("no space"),
            DxError::infra("no space").with_location(Some(place))
        );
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
    fn a_failed_exit_never_becomes_a_zero_byte() {
        for (code, byte) in [
            (Some(0), 0),
            (Some(3), 3),
            (Some(255), 255),
            (Some(256), 1),
            (Some(-0x4000_0000), 1),
            (None, 1),
        ] {
            assert_eq!(exit_byte(code), byte, "{code:?}");
        }
        assert_eq!(exit_code(256), ExitCode::from(1));
        assert_eq!(ExitCode::from(ErrorKind::Usage), ExitCode::from(2));
    }

    #[test]
    fn converts_to_process_exit_code() {
        assert_eq!(ExitCode::from(DxError::usage("x")), ExitCode::from(2));
    }
}
