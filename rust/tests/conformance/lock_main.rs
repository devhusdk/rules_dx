//! Prints an anyhow error message to prove the locked crate links.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", anyhow::anyhow!("hello lock"))
}
