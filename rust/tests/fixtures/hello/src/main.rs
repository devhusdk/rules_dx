// LCOV_EXCL_START - reason: thin shim, issue: 1055
//! Prints the hello greeting.

use std::io::{self, Write as _};

fn main() -> anyhow::Result<()> {
    let greeting = hello::greet("world")?;
    writeln!(io::stdout(), "{greeting}")?;
    Ok(())
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
