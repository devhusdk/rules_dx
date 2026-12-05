//! Prints the digest of the arguments.

use std::env;
use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    let words: Vec<String> = env::args().skip(1).collect();
    writeln!(io::stdout(), "{}", api::digest(words.join(" ")))
}
