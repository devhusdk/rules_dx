extern crate alloc;

use core::fmt;
use serde::de::DeserializeOwned;

pub mod cabal;
mod cabal_fields;
pub mod cabal_freeze;
pub mod composer;
pub mod cpanfile;
pub mod cpanfile_snapshot;
pub mod dub;
pub mod hub;
pub mod opam;
pub mod paket;
mod perl;
pub mod pnpm;
pub mod pubspec_lock;
mod scan;
pub mod stack;
mod version_range;
pub mod zon;

pub use scan::code_chars;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    line: Option<usize>,
    message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
    pub name: String,
    pub version: String,
}

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
        }
    }

    pub(crate) fn unreadable(what: &str, text: &str, line: usize) -> Self {
        Self::at(line, &format!("cannot read the {what} {text:?}"))
    }

    pub(crate) fn at(line: usize, problem: &str) -> Self {
        Self {
            line: Some(line),
            message: format!("{problem} on line {line}"),
        }
    }

    #[inline]
    #[must_use]
    pub const fn line(&self) -> Option<usize> {
        self.line
    }
}

impl fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl core::error::Error for Error {}

fn checked(text: &str) -> Result<&str, Error> {
    dx_conflict::conflict_in(text).map_or_else(
        || Ok(text.strip_prefix('\u{feff}').unwrap_or(text)),
        |message| Err(Error::new(message)),
    )
}

fn is_version(text: &str) -> bool {
    text.split('.')
        .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

fn json(text: &str) -> Result<serde_json::Value, Error> {
    serde_json::from_str(text).map_err(|error| Error {
        line: Some(error.line()),
        message: error.to_string(),
    })
}

fn yaml<T: DeserializeOwned>(text: &str) -> Result<T, Error> {
    yaml_serde::from_str(checked(text)?).map_err(|error| Error {
        line: error.location().map(|location| location.line()),
        message: error.to_string(),
    })
}
