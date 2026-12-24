use std::io::Write as _;

fn main() -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    for (name, value) in std::env::vars_os() {
        writeln!(out, "{}={}", name.display(), value.display())?;
    }
    Ok(())
}
