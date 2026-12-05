//! The build crate.
use core::error::Error;
use std::{env, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let out_dir = env::var("OUT_DIR")?;
    fs::write(
        Path::new(&out_dir).join("generated.rs"),
        "/// Version written by the build script.\npub const GENERATED_VERSION: &str = \"1.0.0\";\n",
    )?;
    Ok(())
}
