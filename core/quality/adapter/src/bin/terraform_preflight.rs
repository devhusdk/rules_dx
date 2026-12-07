//! The `terraform_preflight` subcommand binary: the module-source scan the runner spawns before terraform or trivy reads a Terraform file.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_preflight::terraform_preflight::{EXIT_FAILED, SUBCOMMAND, run_process};
use std::env;
use std::io::{self, Write as _};
use std::process;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut rest = env::args_os().skip(1);
    if rest.next().is_none_or(|arg| arg != SUBCOMMAND) {
        drop(writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        ));
        process::exit(EXIT_FAILED);
    }
    let args: Vec<String> = rest.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
