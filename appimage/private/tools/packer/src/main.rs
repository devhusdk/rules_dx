use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("appimage_packer");

fn main() {
    process::exit(dx_subcommand::run(SUBCOMMAND, appimage_packer::run));
}
