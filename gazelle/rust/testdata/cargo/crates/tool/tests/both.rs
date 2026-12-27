mod common;

#[test]
fn exist() {
    assert!(common::extra().exists());
    assert!(common::cargo_bin("tool").exists());
}
