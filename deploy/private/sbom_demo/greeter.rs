#![deny(clippy::indexing_slicing, clippy::string_slice)]

#[inline]
#[must_use]
pub const fn greeting() -> &'static str {
    "hello"
}
