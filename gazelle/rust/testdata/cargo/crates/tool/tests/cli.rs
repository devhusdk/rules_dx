use std::process::Command;

#[test]
fn runs() {
    let program = env!("CARGO_BIN_EXE_tool");
    assert!(Command::new(program).status().unwrap().success());
}
