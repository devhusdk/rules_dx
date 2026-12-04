//! Runs a compiler once and records its exit code and output in a log file.
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::io::{self, Write as _};
use std::process::{Command, ExitCode};
use std::{env, fs};

const USAGE: &str = "usage: compile_capture <log> [output dir...] -- <program> [args...]";

const USAGE: &str = "usage: compile_capture <log> [output dir...] -- <program> [args...]";
const EXIT_FAILURE: u8 = 2;

fn fail(message: &str) -> ExitCode {
    drop(writeln!(io::stderr(), "{message}"));
    ExitCode::from(EXIT_FAILURE)
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let Some(log) = args.next() else {
        drop(writeln!(io::stderr(), "{USAGE}"));
        return ExitCode::from(2);
    };
    let found = loop {
        match args.next() {
            Some(arg) if arg == "--" => break args.next(),
            Some(dir) => {
                if let Err(error) = fs::create_dir_all(&dir) {
                    drop(writeln!(
                        io::stderr(),
                        "cannot create {}: {error}",
                        dir.display()
                    ));
                    return ExitCode::from(2);
                }
            }
            None => break None,
        }
    };
    let Some(program) = found else {
        drop(writeln!(io::stderr(), "{USAGE}"));
        return ExitCode::from(2);
    };
    let output = match Command::new(&program).args(args).output() {
        Ok(output) => output,
        Err(error) => {
            drop(writeln!(
                io::stderr(),
                "cannot run {}: {error}",
                program.display()
            ));
            return ExitCode::from(2);
        }
    };
    let Some(code) = output.status.code() else {
        drop(writeln!(
            io::stderr(),
            "{} ended without an exit code",
            program.display()
        ));
        return ExitCode::from(2);
    };
    let mut text = format!("exit: {code}\n").into_bytes();
    text.extend_from_slice(&output.stdout);
    text.extend_from_slice(&output.stderr);
    if let Err(error) = fs::write(&log, text) {
        drop(writeln!(
            io::stderr(),
            "cannot write {}: {error}",
            log.display()
        ));
        return ExitCode::from(2);
    }
    ExitCode::SUCCESS
}
