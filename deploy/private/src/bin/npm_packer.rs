use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("npm_packer");

fn main() {
    process::exit(dx_subcommand::run_named(
        SUBCOMMAND,
        dx_deploy_tools::npm_pack_main,
    ));
}
