//! A library that reads the base crate both directly and through a library Clippy skips.

/// Returns six.
#[inline]
#[must_use]
pub const fn six() -> u32 {
    clippy_graph_base::one() + clippy_graph_linted::two() + clippy_graph_unlinted::three()
}
