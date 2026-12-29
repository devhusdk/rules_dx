#[test]
fn parses() {
    assert!(toml::from_str::<toml::Table>("a = 1").is_ok());
}
