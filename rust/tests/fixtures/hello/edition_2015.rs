//! Uses `async` as an identifier to gate the 2015 edition.

/// Returns the larger of one and zero.
#[inline]
#[must_use]
pub fn edition_gate() -> i32 {
    let async = 1_i32;
    async.max(0_i32)
}
