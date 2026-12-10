use suite::value;

#[test]
fn bravo() {
    assert_eq!(toml::Value::from(value()).as_integer(), Some(1));
}
