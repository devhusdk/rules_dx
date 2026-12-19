use codegen_shard::writer::run_os_process;
use std::env;
use std::process;

fn main() {
    process::exit(run_os_process(&env::args_os().skip(1).collect::<Vec<_>>()));
}
