use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("android_ops");

fn main() {
    process::exit(dx_subcommand::run(SUBCOMMAND, dx_android_ops::run));
}
