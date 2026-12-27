//! Crate root.
use core::hash::{Hash, Hasher as _};
use std::collections::hash_map::DefaultHasher;

/// Digest.
#[inline]
pub fn digest<T>(value: T) -> u64
where
    T: Hash,
{
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[cfg(feature = "digest_extra")]
pub mod extra;

#[cfg(test)]
mod tests {
    use super::digest;

    #[test]
    fn digest_is_stable_for_equal_inputs() {
        assert_eq!(digest("worker"), digest("worker"));
    }

    #[test]
    fn digest_differs_for_distinct_inputs() {
        assert_ne!(digest("api"), digest(support::fixture_word()));
    }
}
