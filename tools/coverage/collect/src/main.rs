use std::env;
use std::process;

fn main() {
    process::exit(collect_native::run_process(env::args().skip(1).collect()));
}
