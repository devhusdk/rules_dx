//! Crate root.
/// Returns the first byte.
#[inline]
///
/// # Panics
///
/// Panics when an internal invariant is violated.
pub const fn first(items: &[u8]) -> u8 {
    *items.first().unwrap()
}
