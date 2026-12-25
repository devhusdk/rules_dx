use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("qt_rust_bridge");

fn main() {
    process::exit(dx_subcommand::run(SUBCOMMAND, qt_rust_bridge::run_process));
}
