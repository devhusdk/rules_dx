//! Fixture reporting whether the cc opt-out stamp cfg is set.

/// Returns 1 when the opt-out stamp cfg is set.
#[cfg(has_cc_optout_stamp)]
#[inline]
#[must_use]
pub const fn stamped() -> u32 {
    1
}

/// Returns 0 when the opt-out stamp cfg is unset.
#[cfg(not(has_cc_optout_stamp))]
#[inline]
#[must_use]
pub const fn stamped() -> u32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_present() {
        assert_eq!(stamped(), 1);
    }
}
