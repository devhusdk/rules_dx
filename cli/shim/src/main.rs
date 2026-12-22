use dx_shim::run;
use std::env;
use std::process;

fn main() {
    process::exit(run::main(
        env::args_os().skip(1).collect(),
        option_env!("DX_SHIM_DX_SHA256"),
    ));
}
