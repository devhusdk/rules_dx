use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("symbols_dsym");

fn main() {
    process::exit(dx_subcommand::run_named(
        SUBCOMMAND,
        dx_symbols::entry::dsym,
    ));
}
