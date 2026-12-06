//! Stages a probe of the build script host and target.
use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let mut stdout = io::stdout();
    writeln!(stdout, "cargo:rerun-if-changed=build.rs")?;
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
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
    writeln!(stdout, "cargo:rustc-check-cfg=cfg(has_native_lib_stamp)")?;
    writeln!(stdout, "cargo:rustc-cfg=has_native_lib_stamp")?;
    Ok(())
}
