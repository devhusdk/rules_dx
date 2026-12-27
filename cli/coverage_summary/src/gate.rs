use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use dx_atomic_fs::path_io::read_reason;
use dx_coverage_summary::gate;

#[derive(Debug, Parser)]
#[command(
    name = "coverage_gate",
    about = "Fail when the coverage of one CI cell misses the minimum",
    long_about = "coverage_gate reads the sources report that dx check --coverage wrote, prints \
the result and appends it to --step-summary.\n\nExit codes: 0 the minimum is met or none is set, 2 usage \
error, 1 the minimum is missed or the report cannot be used."
)]
struct Cli {
    #[arg(long, help = "Sources report of the coverage run")]
    report: PathBuf,
    #[arg(long, help = "File the result is appended to")]
    step_summary: PathBuf,
}

fn run(cli: &Cli) -> io::Result<bool> {
    let report = fs::read_to_string(&cli.report).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "{}: {}",
                cli.report.display(),
                read_reason(&cli.report, &err)
            ),
        )
    })?;
    let result = gate(&report).map_err(io::Error::other)?;
    let mut text = format!("{}\n", result.line);
    for error in &result.errors {
        text.push_str(error);
        text.push('\n');
    }
    io::stdout().write_all(text.as_bytes())?;
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&cli.step_summary)
        .and_then(|mut file| file.write_all(text.as_bytes()))?;
    Ok(result.passed)
}

fn main() -> ExitCode {
    match run(&Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            writeln!(io::stderr(), "coverage_gate: {err}").unwrap_or_default();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod gate_tests;
