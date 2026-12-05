//! Prints the consumer hub message.

use std::io::{self, Write};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", consumer_hub_fixture::message())
}
