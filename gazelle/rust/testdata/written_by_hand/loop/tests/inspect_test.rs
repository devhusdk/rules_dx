#[test]
fn inspects() {
    assert!(std::env::var("FILE").is_ok());
}
