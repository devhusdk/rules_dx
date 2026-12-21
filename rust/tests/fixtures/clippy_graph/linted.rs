//! A library Clippy lints, so its Clippy writes the metadata its dependents' Clippy reads.

/// Returns two.
#[inline]
#[must_use]
pub const fn two() -> u32 {
    clippy_graph_base::one() + 1
}
