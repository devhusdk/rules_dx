use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("apple_ops");

fn main() {
    process::exit(dx_subcommand::run(SUBCOMMAND, dx_apple_ops::run));
}
