//! Copies an assembly and instruments the copy with sharpfuzz.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::io::{self, Write as _};
use std::process::{Command, ExitCode};
use std::{env, fs};

fn report(message: &str) {
    let _ignored: io::Result<()> = writeln!(io::stderr(), "{message}");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Ok([sharpfuzz, input, output]) = <[String; 3]>::try_from(args) else {
        report("usage: instrument <sharpfuzz> <input> <output>");
        return ExitCode::from(2);
    };
    if let Err(err) = fs::copy(&input, &output).and_then(|_| {
        let mut perms = fs::metadata(&output)?.permissions();
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "the copy only has to be writable, and on Windows the read-only flag is the whole mode"
        )]
        perms.set_readonly(false);
        fs::set_permissions(&output, perms)
    }) {
        report(&format!("instrument: copying {input} to {output}: {err}"));
        return ExitCode::from(1);
    }
    match Command::new(&sharpfuzz).arg(&output).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => {
            report(&format!("instrument: sharpfuzz failed: {status}"));
            ExitCode::from(1)
        }
        Err(err) => {
            report(&format!("instrument: running {sharpfuzz}: {err}"));
            ExitCode::from(1)
        }
    }
}
