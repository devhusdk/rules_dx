//! The `dx` launcher binary.
#![deny(
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::string_slice
)]

use dx_shim::run;
use std::env;
use std::process;

fn main() {
    process::exit(run::main(env::args_os().skip(1).collect()));
}
