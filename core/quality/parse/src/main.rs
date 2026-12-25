use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("quality_parse");

fn main() {
    process::exit(dx_subcommand::run(
        SUBCOMMAND,
        quality_parse::action::parse_cli,
    ));
}
