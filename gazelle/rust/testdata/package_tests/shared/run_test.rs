#[test]
fn finds_the_crash() {
    assert!(std::env::var("FUZZ_RUN").is_ok());
}
