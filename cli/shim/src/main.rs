//! The `dx` launcher binary.

use dx_shim::run;
use std::env;
use std::process;

fn main() {
    process::exit(run::main(env::args_os().skip(1).collect()));
}
