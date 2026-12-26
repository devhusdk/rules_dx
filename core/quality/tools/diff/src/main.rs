use std::env;
use std::process;

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    process::exit(unified_diff::run_process(&args));
}
