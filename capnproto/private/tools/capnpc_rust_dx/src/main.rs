use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("capnpc_rust_dx");

fn main() {
    process::exit(dx_subcommand::run(SUBCOMMAND, capnpc_rust_dx::run_process));
}
