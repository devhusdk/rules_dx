use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("api_spec_preflight");

fn main() {
    process::exit(dx_subcommand::run(
        SUBCOMMAND,
        api_spec_codegen::preflight::run_process,
    ));
}
