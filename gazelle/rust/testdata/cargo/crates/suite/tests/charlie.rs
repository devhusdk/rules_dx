use suite::value;

#[test]
fn charlie() {
    let table: toml::Table = toml::from_str("a = 1").unwrap();
    assert_eq!(serde_json::json!(table["a"].as_integer()), serde_json::json!(value()));
}
