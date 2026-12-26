//! Fixture library with one rustc warning.

/// Returns a fixed number.
#[inline]
#[must_use]
pub fn count() -> u32 {
    let unread = 2;
    1
}
