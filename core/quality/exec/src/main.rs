#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != "quality_exec") {
        eprintln!("quality_exec: the first argument must be quality_exec");
        process::exit(2);
    }
    let rest: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(quality_exec::run_cli(&rest));
}
