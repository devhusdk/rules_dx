//! Protobuf extract subcommand.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::io::{self, Write as _};
use std::process;

const EXIT_USAGE: i32 = 2;
const SUBCOMMAND: &str = "protobuf_extract";

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut rest = env::args_os().skip(1);
    if rest.next().is_none_or(|arg| arg != SUBCOMMAND) {
        drop(writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        ));
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = rest.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(dx_docs_protobuf_extract::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
