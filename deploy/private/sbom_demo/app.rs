//! Prints the greeting.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", greeter::greeting())
}
