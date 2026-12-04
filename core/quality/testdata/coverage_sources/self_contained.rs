/// Called.
//! Crate root.
#[inline]
pub const fn called() -> u32 {
    1
}

#[cfg(test)]
mod unit;
