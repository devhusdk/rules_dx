//! Fake tool that echoes its arguments and exits with a requested code.

use std::env;
use std::io::{self, Write as _};
use std::process;

fn main() {
    let mut args = env::args().skip(1);
    let code = args
        .next()
        .and_then(|code| code.parse().ok())
        .unwrap_or(2_i32);
    let stderr = args.next().unwrap_or_default();
    for arg in args {
        drop(writeln!(io::stdout(), "ARG:{arg}"));
    }
    if !stderr.is_empty() {
        drop(writeln!(io::stderr(), "{stderr}"));
    }
    process::exit(code);
}
