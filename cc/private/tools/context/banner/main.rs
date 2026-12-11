#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs the toolchain compiler, which exits on its own"
)]

use serde as _;
use std::env;
use std::fs;
use std::process::{Command, ExitCode};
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
    let text = serde_json::to_string(&banners).map_err(|err| Error::UnserializableDatabase {
        reason: err.to_string(),
    })?;
    fs::write(output, format!("{text}\n")).map_err(|err| Error::UnwritableOutput {
        path: output.clone(),
        reason: err.to_string(),
    })
}

fn probe(compiler: &str) -> Result<CompilerBanner, Error> {
    let probe = Command::new(compiler)
        .args(cc_context::version_probe(compiler))
        .output()
        .map_err(|err| Error::Usage(format!("cannot run '{compiler}': {err}")))?;
    let stdout = String::from_utf8_lossy(&probe.stdout);
    let stderr = String::from_utf8_lossy(&probe.stderr);
    if !probe.status.success() {
        return Err(Error::Usage(format!(
            "'{compiler}' version probe failed: {stderr}"
        )));
    }
    Ok(CompilerBanner {
        banner: format!("{stdout}{stderr}"),
        compiler: compiler.to_owned(),
    })
}
