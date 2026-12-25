use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("size_checker");

fn main() {
    process::exit(dx_subcommand::run_named(
        SUBCOMMAND,
        dx_deploy_tools::entry::size_checker,
    ));
}
