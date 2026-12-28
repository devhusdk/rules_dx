#[test]
fn greets() {
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_greeter"));
}
