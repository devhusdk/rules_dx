#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::time::Duration;
use std::env;
use std::fs::File;
use std::io::{self, Write as _};
use std::process::{Command, ExitCode};

use dx_process_core::capture::run_checked;

const SHARPFUZZ_TIMEOUT: Duration = Duration::from_mins(30);

fn report(message: &str) {
    let _ignored: io::Result<()> = writeln!(io::stderr(), "{message}");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Ok([sharpfuzz, input, output]) = <[String; 3]>::try_from(args) else {
        report("usage: instrument <sharpfuzz> <input> <output>");
        return ExitCode::from(2);
    };
    if let Err(err) =
        File::open(&input).and_then(|mut source| io::copy(&mut source, &mut File::create(&output)?))
    {
        report(&format!("instrument: copying {input} to {output}: {err}"));
        return ExitCode::from(1);
    }
    match run_checked(Command::new(&sharpfuzz).arg(&output), SHARPFUZZ_TIMEOUT) {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            report(&format!("instrument: {err}"));
            ExitCode::from(1)
        }
    }
}
