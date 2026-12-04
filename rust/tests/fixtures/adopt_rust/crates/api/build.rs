//! Emits the build stamp cfg.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    let mut out = io::stdout();
    writeln!(out, "cargo:rerun-if-changed=build.rs")?;
    writeln!(out, "cargo:rustc-check-cfg=cfg(has_build_stamp)")?;
    writeln!(out, "cargo:rustc-cfg=has_build_stamp")
}
