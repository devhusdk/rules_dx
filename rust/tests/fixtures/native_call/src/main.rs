//! Prints the native sum.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", native_call::add(2, 3))
}
