use std::path::PathBuf;

pub fn cargo_bin(name: &str) -> PathBuf {
    std::env::var_os(format!("CARGO_BIN_EXE_{name}")).unwrap().into()
}

pub fn extra() -> PathBuf {
    cargo_bin("extra")
}
