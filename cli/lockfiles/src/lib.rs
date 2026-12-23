extern crate alloc;

use core::fmt;

pub mod composer;
pub mod cpanfile;
pub mod cpanfile_snapshot;
pub mod dub;
pub mod hub;
pub mod opam;
mod perl;
pub mod pnpm;
mod scan;
pub mod zon;

pub use scan::code_chars;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    line: Option<usize>,
    message: String,
}

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
        }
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

fn json(text: &str) -> Result<serde_json::Value, Error> {
    serde_json::from_str(text).map_err(|error| Error {
        line: Some(error.line()),
        message: error.to_string(),
    })
}
