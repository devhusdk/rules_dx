#[test]
fn every_program_exists() {
    for name in ["tool", "extra"] {
        assert!(std::env::var_os(format!("CARGO_BIN_EXE_{name}")).is_some());
    }
}
