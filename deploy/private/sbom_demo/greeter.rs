//! Supplies the greeting.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// Returns the greeting text.
#[inline]
#[must_use]
pub const fn greeting() -> &'static str {
    "hello"
}
