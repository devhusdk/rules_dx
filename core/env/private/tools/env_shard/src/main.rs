use dx_subcommand::Subcommand;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("env_shard_writer");

fn main() {
    process::exit(dx_subcommand::run_os(
        SUBCOMMAND,
        env_shard::writer::run_process,
    ));
}
