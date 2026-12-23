extern crate alloc;

use core::fmt;

mod scan;
pub mod zon;

pub use scan::code_chars;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    line: Option<usize>,
    message: String,
}

impl Error {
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
        |message| {
            Err(Error {
                line: None,
                message,
            })
        },
    )
}
