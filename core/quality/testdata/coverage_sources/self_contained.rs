//! Coverage fixture with a self-contained unit test.

/// Returns one.
#[inline]
#[must_use]
pub const fn called() -> u32 {
    1
}

#[cfg(test)]
mod unit;
