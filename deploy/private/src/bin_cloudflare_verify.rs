//! Process shim for the `cloudflare_verify` subcommand.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::iter;
use std::env;
use std::io::{self, Write as _};
use std::process;

const SUBCOMMAND: &str = "cloudflare_verify";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        drop(writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        ));
        process::exit(EXIT_USAGE);
    }
    let named: Vec<String> = iter::once(SUBCOMMAND.to_owned())
        .chain(args.map(|arg| arg.to_string_lossy().into_owned()))
        .collect();
    process::exit(dx_deploy_tools::cloudflare_pages_verify_main(&named));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
