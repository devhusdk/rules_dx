//! Lint fixture with a finding only in code built for Linux on arm64.

/// Returns whether `items` is empty, with a length comparison to zero on one host.
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
#[must_use]
#[inline]
pub const fn empty(items: &[u8]) -> bool {
    items.len() == 0
}
