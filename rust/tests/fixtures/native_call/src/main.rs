//! Prints the sum computed across the C boundary.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", native_call::add(2, 3))
}
