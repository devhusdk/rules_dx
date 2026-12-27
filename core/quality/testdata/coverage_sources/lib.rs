//! Coverage fixture with a split module.

pub mod split;

/// Returns one.
#[inline]
#[must_use]
pub const fn called() -> u32 {
    1
}

#[cfg(test)]
mod tests {
    use super::{called, split::uncalled};

    #[test]
    fn the_modules_return_different_values() {
        assert_ne!(called(), uncalled());
    }
}
