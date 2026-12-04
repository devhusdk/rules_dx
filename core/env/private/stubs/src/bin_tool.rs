//! Stub binary for the env fixture.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "rules_dx env fixture")
}
