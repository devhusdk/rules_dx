//! Runs a compiler and captures its exit code and output into a log file.
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::{Command, ExitCode};

const USAGE: &str = "usage: compile_capture <log> [output dir...] -- <program> [args...]";
const EXIT_FAILURE: u8 = 2;

fn fail(message: &str) -> ExitCode {
    drop(writeln!(io::stderr(), "{message}"));
    ExitCode::from(EXIT_FAILURE)
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let Some(log) = args.next() else {
        return fail(USAGE);
    };
    let found = loop {
        match args.next() {
            Some(arg) if arg == "--" => break args.next(),
            Some(dir) => {
                if let Err(error) = fs::create_dir_all(&dir) {
                    return fail(&format!("cannot create {}: {error}", dir.display()));
                }
            }
            None => break None,
        }
    };
    let Some(program) = found else {
        return fail(USAGE);
    };
    let output = match Command::new(&program).args(args).output() {
        Ok(output) => output,
        Err(error) => {
            return fail(&format!("cannot run {}: {error}", program.display()));
        }
    };
    let Some(code) = output.status.code() else {
        return fail(&format!("{} ended without an exit code", program.display()));
    };
    let mut text = format!("exit: {code}\n").into_bytes();
    text.extend_from_slice(&output.stdout);
    text.extend_from_slice(&output.stderr);
    if let Err(error) = fs::write(&log, text) {
        return fail(&format!("cannot write {}: {error}", log.display()));
    }
    ExitCode::SUCCESS
}
