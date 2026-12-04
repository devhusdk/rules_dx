use std::path::PathBuf;

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: config_schemas <output dir>")?,
    );
    std::fs::create_dir_all(&dir)?;
    let files = [
        (
            "security.schema.json",
            dx_audit::config_schema::security_schema(),
        ),
        (
            "license.schema.json",
            dx_audit::config_schema::licenses_schema(),
        ),
    ];
    for (name, text) in files {
        std::fs::write(dir.join(name), text)?;
    }
    Ok(())
}
