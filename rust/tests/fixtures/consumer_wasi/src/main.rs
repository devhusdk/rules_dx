//! Prints the consumer report and exits with `DX_WASI_EXIT` when set.

use std::env;
use std::io::{self, Write as _};
use std::process;

fn main() -> io::Result<()> {
    let argv: Vec<String> = env::args().skip(1).collect();
    let mut stdout = io::stdout();
    for line in consumer_wasi::report(&argv) {
        writeln!(stdout, "{line}")?;
    }
    if let Ok(code) = env::var("DX_WASI_EXIT") {
        process::exit(code.parse().unwrap_or(1i32));
    }
    Ok(())
}
