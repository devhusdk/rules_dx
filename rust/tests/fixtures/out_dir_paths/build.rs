//! Writes the files cc-rs leaves in `OUT_DIR` when it builds an archive for an Apple target.

use core::error::Error;
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let object = out_dir.join("native.o");
    fs::write(&object, "object")?;
    fs::write(
        out_dir.join("libnative.a.filelist"),
        format!("{}\n", object.display()),
    )?;
    fs::write(out_dir.join("libnative.a"), "archive")?;
    Ok(())
}
