use std::io::Write as _;

fn main() -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    for arg in std::env::args().skip(1) {
        writeln!(out, "{arg}")?;
    }
    Ok(())
}
