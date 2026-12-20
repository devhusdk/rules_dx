//! A library Clippy skips, so only rustc writes its metadata.

/// Returns three.
#[inline]
#[must_use]
pub const fn three() -> u32 {
    clippy_graph_base::one() + 2
}
