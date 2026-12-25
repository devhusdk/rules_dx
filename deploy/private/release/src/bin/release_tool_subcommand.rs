use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("release_tool");

fn main() {
    process::exit(dx_subcommand::run_named(
        SUBCOMMAND,
        dx_release_tools::release_tool_run,
    ));
}
