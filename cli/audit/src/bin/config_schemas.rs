use core::error;
use dx_audit::config_schema;
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn error::Error>> {
    let dir = PathBuf::from(
        env::args()
            .nth(1)
            .ok_or("usage: config_schemas <output dir>")?,
    );
    fs::create_dir_all(&dir)?;
    let files = [
        ("security.schema.json", config_schema::security_schema()),
        ("license.schema.json", config_schema::licenses_schema()),
    ];
    for (name, text) in files {
        dx_atomic_fs::write_scratch(&dir.join(name), text.as_bytes())?;
    }
    Ok(())
}
