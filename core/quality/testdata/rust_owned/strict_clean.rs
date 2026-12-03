//! Fixture that passes every strict clippy lint.

/// Returns whether the text is empty.
#[inline]
#[must_use]
pub const fn is_blank(text: &str) -> bool {
    text.is_empty()
}
