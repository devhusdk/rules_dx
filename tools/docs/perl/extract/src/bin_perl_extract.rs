//! Command-line entry point for the Perl documentation extractor.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::io::{self, Write as _};
use std::process;

const EXIT_USAGE: i32 = 2;
const SUBCOMMAND: &str = "perl_extract";

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        let _ignored: io::Result<()> = writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        );
        process::exit(EXIT_USAGE);
    }
    let rest: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(dx_docs_perl_extract::run_process(&rest));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
