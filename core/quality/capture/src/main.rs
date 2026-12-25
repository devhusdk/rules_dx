use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("capture");

fn main() {
    process::exit(dx_subcommand::run_os(SUBCOMMAND, capture::run_process));
}
