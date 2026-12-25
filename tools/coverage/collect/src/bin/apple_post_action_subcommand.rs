use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("apple_post_action");

fn main() {
    process::exit(dx_subcommand::run(
        SUBCOMMAND,
        collect_native::apple_post::run_process,
    ));
}
