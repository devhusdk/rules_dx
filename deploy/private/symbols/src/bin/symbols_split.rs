use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("symbols_split");

fn main() {
    process::exit(dx_subcommand::run_named(
        SUBCOMMAND,
        dx_symbols::entry::split,
    ));
}
