//! Prints what the library declares.

use std::io::{self, Write as _};

fn main() -> anyhow::Result<()> {
    let greeting = hello::greet(crate_kinds::TITLE)?;
    writeln!(io::stdout(), "{greeting} {}", crate_kinds::declare("Kind"))?;
    Ok(())
}
