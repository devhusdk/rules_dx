//! The ocaml cc driver crate.

use std::env;
use std::io::{self, Write as _};
use std::process;
const SUBCOMMAND: &str = "ocaml_dune";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut args = env::args_os();
    let argv0 = args.next().unwrap_or_default();
    if ocaml_cc_driver::is_driver(&argv0) {
        process::exit(ocaml_cc_driver::run_tool(&argv0, args.collect()));
    }
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        let _ignored: io::Result<()> = writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        );
        process::exit(EXIT_USAGE);
    }
    let dune_args: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(ocaml_cc_driver::run_dune(&dune_args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
