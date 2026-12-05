//! Uses `async` as an identifier to gate the 2015 edition.

/// Returns the larger of one and zero.
#[inline]
#[must_use]
pub fn edition_gate() -> i32 {
    let r#async = 1i32;
    r#async.max(0i32)
}
