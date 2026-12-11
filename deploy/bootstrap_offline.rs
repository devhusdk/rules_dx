#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_bootstrap::{Command, parse_args, run, usage};
use dx_deploy_tools::Env;
use std::env::{self, consts};
use std::io::{self, Write as _};
use std::process::ExitCode;

fn report(message: &str) {
    let _ignored: io::Result<()> = writeln!(io::stderr(), "{message}");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let options = match parse_args(&args, &Env::process()) {
        Ok(Command::Help) => {
            let _ignored: io::Result<()> = writeln!(io::stdout(), "{}", usage());
            return ExitCode::SUCCESS;
        }
        Ok(Command::Bootstrap(options)) => options,
        Ok(_) => return ExitCode::FAILURE,
        Err(detail) => {
            report(&format!("bootstrap-offline: {detail}"));
            report(&usage());
            return ExitCode::FAILURE;
        }
    };
    match run(&options, consts::OS, consts::ARCH) {
        Ok(()) => ExitCode::SUCCESS,
        Err(refusal) => {
            report(&format!("bootstrap-offline: {refusal}"));
            ExitCode::FAILURE
        }
    }
}
