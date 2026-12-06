//! A clippy-clean crate whose generated lint test must join a suite.

/// Returns the answer.
#[must_use]
#[inline]
pub const fn answer() -> u8 {
    42
}
