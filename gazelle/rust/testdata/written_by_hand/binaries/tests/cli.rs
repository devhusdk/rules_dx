#[test]
fn greets() {
    assert!(std::process::Command::new(env!("CARGO_BIN_EXE_greet-user")).status().unwrap().success());
}
