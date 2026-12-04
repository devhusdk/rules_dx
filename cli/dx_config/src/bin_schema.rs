//! Writes the dx config JSON schema to the path given as the first argument.

use core::error::Error;
use std::env;
use std::fs;

use dx_config::schema::dx_schema;

fn main() -> Result<(), Box<dyn Error>> {
    let out = env::args()
        .nth(1)
        .ok_or("usage: dx_schema <output path>")?;
    fs::write(out, dx_schema())?;
    Ok(())
}
