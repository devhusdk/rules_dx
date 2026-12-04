//! Coverage fixture with a split module.

pub mod split;

/// Returns one.
#[inline]
#[must_use]
pub const fn called() -> u32 {
    1
}
