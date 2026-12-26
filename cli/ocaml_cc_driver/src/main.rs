use dx_subcommand::{Subcommand, run};
use ocaml_cc_driver::{run_by_argv0, run_dune};
use std::env;
use std::process;

const SUBCOMMAND: Subcommand = Subcommand::new("ocaml_dune", module_path!());

fn main() {
    if let Some(status) = run_by_argv0(env::args_os()) {
        process::exit(status);
    }
    process::exit(run(SUBCOMMAND, run_dune));
}
