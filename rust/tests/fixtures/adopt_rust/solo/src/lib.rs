//! Solo adopt fixture crate.

pub mod net;

/// Joins words with single spaces.
#[inline]
#[must_use]
pub fn join(words: &[&str]) -> String {
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn join_matches_std_join() {
        assert_eq!(join(&["a", "b"]), "a b");
    }
}
