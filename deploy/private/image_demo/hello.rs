//! Demo binary printing a greeting inside an OCI image.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "hello from an oci image")
}
