<<<<<<< HEAD
//! Prints the native sum.
=======
//! Prints the sum computed across the C boundary.
>>>>>>> origin/main

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "{}", native_call::add(2, 3))
}
