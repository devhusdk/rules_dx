use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("oapi_codegen");

fn main() {
    process::exit(dx_subcommand::run(
        SUBCOMMAND,
        api_spec_codegen::oapi_codegen::run_process,
    ));
}
