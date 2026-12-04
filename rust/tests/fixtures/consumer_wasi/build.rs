//! Exports the build target and script family.

use std::env;
use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    let target = env::var("TARGET").map_err(io::Error::other)?;
    let family = if cfg!(target_family = "wasm") {
        "wasm"
    } else {
        "native"
    };
    let mut out = io::stdout();
    writeln!(out, "cargo:rustc-env=DX_WASI_BUILD_TARGET={target}")?;
    writeln!(out, "cargo:rustc-env=DX_WASI_BUILD_SCRIPT_FAMILY={family}")
}
