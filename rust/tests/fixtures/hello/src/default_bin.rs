//! Prints the default library value.

use std::io::{self, Write as _};

fn main() {
    let _ignored: io::Result<()> = writeln!(io::stdout(), "{}", default_lib::value());
}
