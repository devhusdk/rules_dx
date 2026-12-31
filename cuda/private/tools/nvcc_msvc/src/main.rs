use std::env;
use std::process;

fn main() {
    let mut args = env::args_os();
    let argv0 = args.next().unwrap_or_default();
    process::exit(nvcc_msvc::run_tool(&argv0, args.collect()));
}
