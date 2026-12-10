//! Expands both fixture proc macros.

/// Returns the answer through both macros.
#[inline]
#[must_use]
pub const fn answer() -> u8 {
    proc_macro_exec_dx::dx_identity!(proc_macro_exec_upstream::answer!())
}

/// Returns the answer from the plain crate.
#[inline]
#[must_use]
pub const fn plain() -> u8 {
    proc_macro_exec_plain::ANSWER
}
