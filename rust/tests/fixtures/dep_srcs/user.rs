//! Expands a macro that a direct dependency re-exports from a transitive one.

/// Returns 255 as `0xff`.
#[inline]
#[must_use]
pub fn ff() -> String {
    dep_srcs_outer::hex!(255)
}

#[inline]
#[must_use]
pub const fn answer() -> u32 {
    dep_srcs_generated::answer()
}
