#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin wrapper, issue: 1055
use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{self, Command};

use dx_deploy_tools::{bin_cannot, bin_usage, stage_regular_files};
use dx_process_core::capture::{Captured, run_captured};

const NFPM_TIMEOUT: Duration = Duration::from_mins(15);

fn forward(out: &Captured) -> io::Result<()> {
    io::stdout().write_all(&out.stdout)?;
    io::stderr().write_all(&out.stderr)
}

fn run(argv: &[String]) -> i32 {
    let usage = || bin_usage("nfpm_stage", "<stage> <src>... -- <nfpm> <arg>...");
    let Some(split) = argv.iter().position(|arg| arg == "--") else {
        return usage();
    };
    let (head, tail) = argv.split_at(split);
    let (Some((stage_arg, srcs)), Some((nfpm, nfpm_args))) = (
        head.get(1..).and_then(|rest| rest.split_first()),
        tail.get(1..).and_then(|rest| rest.split_first()),
    ) else {
        return usage();
    };
    let stage = Path::new(stage_arg);
    // LCOV_EXCL_STOP - reason: end thin wrapper, issue: 1055
    if let Err(error) = stage_regular_files(stage, srcs) {
        return bin_cannot("nfpm_stage", "stage files into", stage, error);
    }
    let packaged = run_captured(Command::new(nfpm).args(nfpm_args), NFPM_TIMEOUT);
    let _unused = fs::remove_dir_all(stage);
    match packaged {
        Ok(out) => match forward(&out) {
            Ok(()) => out.code.unwrap_or(1),
            Err(error) => bin_cannot(
                "nfpm_stage",
                "forward the output of",
                Path::new(nfpm),
                error,
            ),
        },
        Err(error) => bin_cannot("nfpm_stage", "run", Path::new(nfpm), error),
    }
}

fn main() {
    process::exit(run(&env::args().collect::<Vec<_>>()));
}
