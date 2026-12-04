//! Crate root.

use std::env;
use std::process;
fn main() {
    let mut args = env::args().skip(1);
    let code = args
        .next()
        .and_then(|code| code.parse().ok())
        .unwrap_or(2_i32);
    let stderr = args.next().unwrap_or_default();
    for arg in args {
        println!("ARG:{arg}");
    }
    if !stderr.is_empty() {
        eprintln!("{stderr}");
    }
    process::exit(code);
}
