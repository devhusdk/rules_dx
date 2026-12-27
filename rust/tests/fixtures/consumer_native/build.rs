//! Stages generated bindings and a host/target probe for the consumer.

use core::error::Error;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let mut stdout = io::stdout();
    writeln!(stdout, "cargo:rerun-if-changed=build.rs")?;
    let src = PathBuf::from(env::var("DX_NATIVE_BINDINGS_SRC")?);
    let bindings = fs::read_to_string(&src)?;
    for symbol in ["consumer_add", "consumer_offset"] {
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
            "/// Host the build script ran on.\n\
            pub const BUILD_SCRIPT_HOST: &str = {host:?};\n\
            /// Target the build script built for.\n\
            pub const BUILD_SCRIPT_TARGET: &str = {target:?};\n"
        ),
    )?;
    writeln!(
        stdout,
        "cargo:rustc-check-cfg=cfg(has_consumer_native_stamp)"
    )?;
    writeln!(stdout, "cargo:rustc-cfg=has_consumer_native_stamp")?;
    Ok(())
}
