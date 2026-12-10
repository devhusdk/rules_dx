use suite::value;

#[test]
fn alpha() {
    assert_eq!(serde_json::json!(value()), 1);
}
