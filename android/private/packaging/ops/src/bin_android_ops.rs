#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::io::{self, Write as _};
use std::process;

const EXIT_USAGE: i32 = 2;
const SUBCOMMAND: &str = "android_ops";

fn main() {
    let mut rest = env::args_os().skip(1);
    if rest.next().is_none_or(|arg| arg != SUBCOMMAND) {
        drop(writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        ));
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = rest.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(i32::from(dx_android_ops::run(&args)));
}
