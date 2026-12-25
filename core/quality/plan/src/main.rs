use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("quality_plan");

fn main() {
    process::exit(dx_subcommand::run(
        SUBCOMMAND,
        quality_runner::split::plan_cli,
    ));
}
