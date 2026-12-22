#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::ffi::OsString;
use std::process;

fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != "capture") {
        eprintln!("capture: the first argument must be capture");
        process::exit(2);
    }
    process::exit(capture::run_process(&args.collect::<Vec<OsString>>()));
}
