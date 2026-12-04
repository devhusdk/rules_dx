/// Is blank.
//! Crate root.
#[inline]
pub const fn is_blank(s: &str) -> bool {
    let unused = 1_i32;
    s.len() == 0
}
