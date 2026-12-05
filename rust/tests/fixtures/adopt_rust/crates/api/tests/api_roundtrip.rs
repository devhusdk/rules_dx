//! Roundtrip test for the fixture word.

mod cases;

#[cfg(test)]
mod tests {
    use support::fixture_word;

    #[test]
    fn digest_supports_the_fixture_word() {
        let hashed = api::digest(fixture_word());
        assert_eq!(hashed, api::digest("worker"));
    }
}
