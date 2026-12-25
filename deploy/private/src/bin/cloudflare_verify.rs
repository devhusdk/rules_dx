use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("cloudflare_verify");

fn main() {
    process::exit(dx_subcommand::run_named(
        SUBCOMMAND,
        dx_deploy_tools::cloudflare_pages_verify_main,
    ));
}
