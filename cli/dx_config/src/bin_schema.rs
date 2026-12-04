fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .ok_or("usage: dx_schema <output path>")?;
    std::fs::write(out, dx_config::schema::dx_schema())?;
    Ok(())
}
