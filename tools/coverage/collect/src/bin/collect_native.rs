use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("collect_native");

fn main() {
    process::exit(dx_subcommand::run(SUBCOMMAND, collect_native::run_process));
}
