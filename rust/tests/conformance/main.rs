#![deny(clippy::indexing_slicing, clippy::string_slice)]
//! Prints the greeting.

use std::io::{self, Write};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", conformance::greet("world"))
}
