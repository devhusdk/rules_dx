#![deny(clippy::indexing_slicing, clippy::string_slice)]

use serde as _;
use std::env;
use std::fs;
use std::io::Write as _;
use std::process::{Command, ExitCode};

use dx_process_core::capture;
use thiserror as _;

use cc_context::{CompilerBanner, Error};

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<String>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Error> {
    let (output, compilers) = args
        .split_first()
        .ok_or_else(|| Error::Usage("usage: banner <output> <compiler>...".to_owned()))?;
    let banners = compilers
        .iter()
        .map(|compiler| probe(compiler))
        .collect::<Result<Vec<CompilerBanner>, Error>>()?;
    fs::File::create(output)
        .and_then(|mut file| {
            serde_json::to_writer(&mut file, &banners)?;
            writeln!(file)
        })
        .map_err(|err| Error::UnwritableOutput {
            path: output.clone(),
            reason: err.to_string(),
        })
}

fn probe(compiler: &str) -> Result<CompilerBanner, Error> {
    let probe = capture::run_checked(
        Command::new(compiler).args(cc_context::version_probe(compiler)),
        capture::DEFAULT_TIMEOUT,
    )
    .map_err(|err| Error::Usage(err.to_string()))?;
    Ok(CompilerBanner {
        banner: cc_context::normalize_banner(
            &String::from_utf8_lossy(&probe.stdout),
            &String::from_utf8_lossy(&probe.stderr),
        ),
        compiler: compiler.to_owned(),
    })
}
