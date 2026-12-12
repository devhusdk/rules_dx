use std::env;
use std::process;

fn main() {
    process::exit(msvc_paths::run_lib(env::args().skip(1).collect()));
}
