//! Fixture that has no findings.

/// Returns whether the text is empty.
#[inline]
#[must_use]
pub const fn is_blank(text: &str) -> bool {
    text.is_empty()
}
