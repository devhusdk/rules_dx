//! Lint fixture whose findings are only in code built for Windows or macOS.

/// Returns whether `items` is empty, with a length comparison to zero on Windows.
#[cfg(windows)]
#[must_use]
#[inline]
pub const fn empty(items: &[u8]) -> bool {
    items.len() == 0
}

/// Returns `count`, through a needless `return` on macOS.
#[cfg(target_os = "macos")]
#[must_use]
#[inline]
pub const fn same(count: u8) -> u8 {
    return count;
}
