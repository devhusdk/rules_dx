//! Prints the consumer hub message.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", consumer_hub_fixture::message())
}
