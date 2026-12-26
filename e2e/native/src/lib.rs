//! A Rust library the e2e consumer builds, tests and lints.

#[cfg(unix)]
cfg_if::cfg_if! {
    if #[cfg(target_os = "linux")] {
        /// The system this library is built for.
        pub const SYSTEM: &str = "linux";
    } else {
        /// The system this library is built for.
        pub const SYSTEM: &str = "unix";
    }
}

/// Joins `words` with single spaces.
#[must_use]
#[inline]
pub fn join(words: &[&str]) -> String {
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn join_matches_std_join() {
        assert_eq!(join(&["poly", "glot"]), "poly glot");
    }
}
