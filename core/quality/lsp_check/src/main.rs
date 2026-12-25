use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("lsp_check");

fn main() {
    process::exit(dx_subcommand::run(
        SUBCOMMAND,
        lsp_check::entry::run_process,
    ));
}
