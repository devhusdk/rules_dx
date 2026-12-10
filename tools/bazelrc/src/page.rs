use core::error::Error;
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let out = PathBuf::from(env::args_os().nth(1).ok_or("usage: preset_page OUT")?);
    fs::write(&out, dx_preset::page()).map_err(|error| format!("{}: {error}", out.display()))?;
    Ok(())
}
