use core::error::Error;
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let generated = PathBuf::from(env::var("OUT_DIR")?).join("generated.rs");
    fs::write(generated, "pub const GENERATED: &str = \"generated\";\n")?;
    Ok(())
}
