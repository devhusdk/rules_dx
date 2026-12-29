#[test]
fn empty() {
    assert!(tar::Archive::new(&[][..]).entries().is_ok());
}
