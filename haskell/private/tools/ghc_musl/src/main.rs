#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

fn main() {
    let mut args = env::args_os();
    let argv0 = args.next().unwrap_or_default();
    process::exit(ghc_musl::run_tool(&argv0, args.collect()));
}
