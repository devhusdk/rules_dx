use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("symbols_pdb");

fn main() {
    process::exit(dx_subcommand::run_named(SUBCOMMAND, dx_symbols::entry::pdb));
}
