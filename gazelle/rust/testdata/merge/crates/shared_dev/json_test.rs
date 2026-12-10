#[test]
fn parses() {
    assert!(serde_json::from_str::<serde_json::Value>("1").is_ok());
}
