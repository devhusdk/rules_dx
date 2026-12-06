//! Fixture library whose identity the cxx bridge test checks.

/// Implements identity version.
#[inline]
#[must_use]
pub const fn identity_version() -> &'static str {
    "1.0.200"
}

/// Implements add.
#[inline]
#[must_use]
pub const fn add(left: u64, right: u64) -> u64 {
    left.wrapping_add(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_numbers() {
        assert_eq!(add(2, 3), 5);
    }
}
