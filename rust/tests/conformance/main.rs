#![deny(clippy::indexing_slicing, clippy::string_slice)]
//! Prints the greeting.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", conformance::greet("world"))
}
