//! Stages the generated bindings and a host and target probe.

use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = io::stdout().lock();
    writeln!(out, "cargo:rerun-if-changed=build.rs")?;
    let src = PathBuf::from(env::var("DX_NATIVE_BINDINGS_SRC")?);
    let bindings = fs::read_to_string(&src)?;
    for symbol in ["native_add", "native_div", "native_offset"] {
        if !bindings.contains(symbol) {
            return Err(format!("generated bindings are missing {symbol}").into());
        }
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    fs::write(out_dir.join("bindings.rs"), bindings)?;
    let host = env::var("HOST")?;
    let target = env::var("TARGET")?;
    fs::write(
        out_dir.join("build_probe.rs"),
        format!(
            "pub const BUILD_SCRIPT_HOST: &str = {host:?};\n\
            pub const BUILD_SCRIPT_TARGET: &str = {target:?};\n"
        ),
    )?;
    writeln!(out, "cargo:rustc-check-cfg=cfg(has_native_call_stamp)")?;
    writeln!(out, "cargo:rustc-cfg=has_native_call_stamp")?;
    Ok(())
}
